use crate::{LayerBuffer, java::Java};
use ndk::{
    hardware_buffer::HardwareBufferUsage,
    media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader},
};
use parking_lot::{Condvar, Mutex};
use std::{
    io,
    os::fd::OwnedFd,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

/// The reader, shared by every frame acquired from it: deleting a reader
/// returns its images, so it outlives them.
struct Reader {
    reader: ImageReader,
    latest: Mutex<Latest>,
    published: Condvar,
    /// Whether acquiring stopped because every image was in use. The producer may
    /// replace the frame left queued without the listener hearing of it, so the
    /// next frame released acquires it.
    exhausted: AtomicBool,
}

// SAFETY: `AImageReader` is thread-safe; its listener only runs `Send` code.
unsafe impl Send for Reader {}
unsafe impl Sync for Reader {}

#[derive(Default)]
struct Latest {
    sequence: u64,
    frame: Option<Frame>,
    closed: bool,
}

/// An image acquired from the reader with the producer's ready fence.
pub struct Frame {
    image: Image,
    fence: Option<OwnedFd>,
    reader: Arc<Reader>,
}

// SAFETY: an `AImage` may be used and deleted on any thread.
unsafe impl Send for Frame {}

impl Frame {
    pub fn hardware_buffer(&self) -> io::Result<*mut ndk_sys::AHardwareBuffer> {
        Ok(self
            .image
            .hardware_buffer()
            .map_err(io::Error::other)?
            .as_ptr())
    }

    pub fn take_fence(&mut self) -> Option<OwnedFd> {
        self.fence.take()
    }

    /// Returns the buffer to the producer once `fence` signals.
    pub fn release(mut self, fence: Option<OwnedFd>) {
        match fence.or_else(|| self.fence.take()) {
            Some(fence) => self.image.delete_async(fence),
            None => drop(self.image),
        }
        if self.reader.exhausted.swap(false, Ordering::AcqRel) {
            ImageStream::acquire(self.reader);
        }
    }
}

impl LayerBuffer for Frame {
    fn hardware_buffer(&self) -> io::Result<*mut ndk_sys::AHardwareBuffer> {
        Frame::hardware_buffer(self)
    }

    fn take_fence(&mut self) -> Option<OwnedFd> {
        Frame::take_fence(self)
    }

    fn release(self: Box<Self>, fence: Option<OwnedFd>) {
        Frame::release(*self, fence);
    }
}

/// The consumer end of one guest screen. The guest receives the reader's
/// window as a `Surface` and renders into it; each queued buffer becomes the
/// latest frame, replacing one nobody took.
pub struct ImageStream {
    reader: Arc<Reader>,
    session: String,
    index: u32,
}

impl ImageStream {
    const MAX_IMAGES: i32 = 6;

    /// Creates the screen at the display's size and publishes its `Surface`
    /// for the session's guest.
    pub fn publish(session: &str, index: u32) -> io::Result<Self> {
        let (width, height) = Java::display_size()?;
        let usage = HardwareBufferUsage::GPU_SAMPLED_IMAGE
            | HardwareBufferUsage::GPU_COLOR_OUTPUT
            | HardwareBufferUsage::COMPOSER_OVERLAY;
        let mut reader = ImageReader::new_with_usage(
            width,
            height,
            ImageFormat::PRIVATE,
            usage,
            Self::MAX_IMAGES,
        )
        .map_err(io::Error::other)?;
        let mut listening = Ok(());
        let reader = Arc::new_cyclic(|weak: &Weak<Reader>| {
            let weak = weak.clone();
            listening = reader.set_image_listener(Box::new(move |_| {
                if let Some(reader) = weak.upgrade() {
                    Self::acquire(reader);
                }
            }));
            Reader {
                reader,
                latest: Mutex::default(),
                published: Condvar::new(),
                exhausted: AtomicBool::new(false),
            }
        });
        listening.map_err(io::Error::other)?;
        Java::publish(
            session,
            index,
            &reader.reader.window().map_err(io::Error::other)?,
        )?;
        Ok(Self {
            reader,
            session: session.to_owned(),
            index,
        })
    }

    /// Takes every queued image, keeping the newest. Acquiring the latest
    /// image directly hands back a fence the platform already gave away
    /// when it skips older images.
    fn acquire(reader: Arc<Reader>) {
        loop {
            let mut latest = reader.latest.lock();
            if latest.closed {
                return;
            }
            // SAFETY: the fence travels with the image; consumers wait on it.
            let acquired = unsafe { reader.reader.acquire_next_image_async() };
            let (image, fence) = match acquired {
                Ok(AcquireResult::Image(image)) => image,
                Ok(AcquireResult::NoBufferAvailable) => return,
                Ok(AcquireResult::MaxImagesAcquired) => {
                    if reader.exhausted.swap(true, Ordering::AcqRel) {
                        return;
                    }
                    continue;
                }
                Err(error) => {
                    tracing::warn!("polymer: acquiring a guest frame failed: {error}");
                    return;
                }
            };
            let skipped = latest.frame.replace(Frame {
                image,
                fence,
                reader: reader.clone(),
            });
            latest.sequence += 1;
            reader.published.notify_all();
            drop(latest);
            if let Some(skipped) = skipped {
                skipped.release(None);
            }
        }
    }

    pub fn size(&self) -> io::Result<(u32, u32)> {
        let reader = &self.reader.reader;
        Ok((
            reader.width().map_err(io::Error::other)? as u32,
            reader.height().map_err(io::Error::other)? as u32,
        ))
    }

    /// Blocks until a frame newer than `observed` arrives, returning its
    /// sequence, or `None` once closed.
    pub fn wait_beyond(&self, observed: u64) -> Option<u64> {
        let mut latest = self.reader.latest.lock();
        while !latest.closed && latest.sequence <= observed {
            self.reader.published.wait(&mut latest);
        }
        (!latest.closed).then_some(latest.sequence)
    }

    pub fn take(&self) -> Option<Frame> {
        self.reader.latest.lock().frame.take()
    }

    pub fn close(&self) {
        let mut latest = self.reader.latest.lock();
        latest.closed = true;
        let frame = latest.frame.take();
        self.reader.published.notify_all();
        drop(latest);
        if let Some(frame) = frame {
            frame.release(None);
        }
    }
}

impl Drop for ImageStream {
    fn drop(&mut self) {
        self.close();
        if let Err(error) = Java::withdraw(&self.session, self.index) {
            tracing::warn!("polymer: withdrawing a guest screen failed: {error}");
        }
    }
}
