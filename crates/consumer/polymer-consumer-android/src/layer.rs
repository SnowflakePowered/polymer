use ndk_sys::{AHardwareBuffer, ANativeWindow, ARect};
use parking_lot::Mutex;
use std::{
    ffi::{CStr, c_int, c_void},
    io,
    os::fd::{IntoRawFd, OwnedFd},
    ptr::NonNull,
    sync::Arc,
};

#[repr(C)]
struct ASurfaceControl {
    _private: [u8; 0],
}

#[repr(C)]
struct ASurfaceTransaction {
    _private: [u8; 0],
}

#[repr(C)]
struct ASurfaceTransactionStats {
    _private: [u8; 0],
}

type OnComplete = unsafe extern "C" fn(context: *mut c_void, stats: *mut ASurfaceTransactionStats);

#[link(name = "android")]
unsafe extern "C" {
    fn ASurfaceControl_createFromWindow(
        parent: *mut ANativeWindow,
        name: *const std::ffi::c_char,
    ) -> *mut ASurfaceControl;
    fn ASurfaceControl_release(control: *mut ASurfaceControl);
    fn ASurfaceTransaction_create() -> *mut ASurfaceTransaction;
    fn ASurfaceTransaction_delete(transaction: *mut ASurfaceTransaction);
    fn ASurfaceTransaction_apply(transaction: *mut ASurfaceTransaction);
    fn ASurfaceTransaction_setOnComplete(
        transaction: *mut ASurfaceTransaction,
        context: *mut c_void,
        callback: OnComplete,
    );
    fn ASurfaceTransaction_setBuffer(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        buffer: *mut AHardwareBuffer,
        acquire_fence: c_int,
    );
    fn ASurfaceTransaction_setGeometry(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        source: *const ARect,
        destination: *const ARect,
        transform: i32,
    );
    fn ASurfaceTransaction_setColor(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        r: f32,
        g: f32,
        b: f32,
        alpha: f32,
        dataspace: c_int,
    );
    fn ASurfaceTransaction_setVisibility(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        visibility: i8,
    );
    fn ASurfaceTransaction_setZOrder(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        z_order: i32,
    );
    fn ASurfaceTransaction_setBufferAlpha(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        alpha: f32,
    );
    fn ASurfaceTransaction_reparent(
        transaction: *mut ASurfaceTransaction,
        control: *mut ASurfaceControl,
        parent: *mut ASurfaceControl,
    );
    fn ASurfaceTransactionStats_getPreviousReleaseFenceFd(
        stats: *mut ASurfaceTransactionStats,
        control: *mut ASurfaceControl,
    ) -> c_int;
}

/// Where a layer's buffer shows: `source` in buffer pixels, `destination`
/// in the parent window's pixels, and `transform` an
/// `ANATIVEWINDOW_TRANSFORM_*` applied between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub source: [i32; 4],
    pub destination: [i32; 4],
    pub transform: i32,
    pub alpha: f32,
    pub z_order: i32,
}

/// A buffer a layer shows, handed back with the fence the display signals
/// once it stops reading it.
pub trait LayerBuffer: Send {
    fn hardware_buffer(&self) -> io::Result<*mut AHardwareBuffer>;
    /// The fence that signals once the buffer's contents are ready.
    fn take_fence(&mut self) -> Option<OwnedFd>;
    fn release(self: Box<Self>, fence: Option<OwnedFd>);
}

struct Control(NonNull<ASurfaceControl>);

// SAFETY: surface controls are reference counted and thread-safe.
unsafe impl Send for Control {}
unsafe impl Sync for Control {}

impl Drop for Control {
    fn drop(&mut self) {
        unsafe { ASurfaceControl_release(self.0.as_ptr()) };
    }
}

/// The frame a transaction replaced, released with the fence the system
/// reports once it stops reading it.
struct Completion {
    control: Arc<Control>,
    replaced: Option<Box<dyn LayerBuffer>>,
}

impl Completion {
    unsafe extern "C" fn complete(context: *mut c_void, stats: *mut ASurfaceTransactionStats) {
        let completion = unsafe { Box::from_raw(context.cast::<Completion>()) };
        let Some(replaced) = completion.replaced else {
            return;
        };
        let fence = unsafe {
            ASurfaceTransactionStats_getPreviousReleaseFenceFd(stats, completion.control.0.as_ptr())
        };
        // SAFETY: the system hands over ownership of the reported fence.
        replaced
            .release((fence >= 0).then(|| unsafe { std::os::fd::FromRawFd::from_raw_fd(fence) }));
    }
}

struct Transaction(NonNull<ASurfaceTransaction>);

impl Transaction {
    fn new() -> Self {
        Self(
            NonNull::new(unsafe { ASurfaceTransaction_create() })
                .expect("transactions are always created"),
        )
    }

    /// Applies the transaction, releasing the frame `completion` replaced, if any, once the display stops reading it.
    fn apply(self, completion: Completion) {
        if completion.replaced.is_some() {
            let context = Box::into_raw(Box::new(completion)).cast();
            unsafe {
                ASurfaceTransaction_setOnComplete(self.0.as_ptr(), context, Completion::complete)
            };
        }
        unsafe { ASurfaceTransaction_apply(self.0.as_ptr()) };
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        unsafe { ASurfaceTransaction_delete(self.0.as_ptr()) };
    }
}

/// A child of a window's surface that shows guest frames directly, so the
/// hardware composer can scan them out without a copy.
pub struct Layer {
    control: Arc<Control>,
    shown: Mutex<Option<Box<dyn LayerBuffer>>>,
    placement: Mutex<Option<Placement>>,
}

impl Layer {
    /// # Safety
    /// `parent` must be a valid window.
    pub unsafe fn new(parent: NonNull<ANativeWindow>, name: &CStr) -> io::Result<Self> {
        let control = unsafe { ASurfaceControl_createFromWindow(parent.as_ptr(), name.as_ptr()) };
        let control = NonNull::new(control)
            .ok_or_else(|| io::Error::other("the window has no surface control"))?;
        Ok(Self {
            control: Arc::new(Control(control)),
            shown: Mutex::new(None),
            placement: Mutex::new(None),
        })
    }

    /// Moves the layer, or hides it with `None`; a shown frame moves at once.
    pub fn place(&self, placement: Option<Placement>) {
        let mut current = self.placement.lock();
        if *current == placement {
            return;
        }
        *current = placement;
        if self.shown.lock().is_none() {
            return;
        }
        let transaction = Transaction::new();
        self.configure(&transaction, placement);
        transaction.apply(Completion {
            control: self.control.clone(),
            replaced: None,
        });
    }

    /// Shows the layer as opaque black over `destination`, or hides it with
    /// `None`.
    pub fn fill(&self, placement: Option<Placement>) {
        let transaction = Transaction::new();
        if let Some(placement) = placement {
            unsafe {
                ASurfaceTransaction_setColor(
                    transaction.0.as_ptr(),
                    self.control.0.as_ptr(),
                    0.0,
                    0.0,
                    0.0,
                    placement.alpha,
                    0,
                )
            };
        }
        self.configure(&transaction, placement);
        transaction.apply(Completion {
            control: self.control.clone(),
            replaced: None,
        });
    }

    fn configure(&self, transaction: &Transaction, placement: Option<Placement>) {
        let control = self.control.0.as_ptr();
        let Some(placement) = placement else {
            unsafe { ASurfaceTransaction_setVisibility(transaction.0.as_ptr(), control, 0) };
            return;
        };
        let [left, top, right, bottom] = placement.source;
        let source = ARect {
            left,
            top,
            right,
            bottom,
        };
        let [left, top, right, bottom] = placement.destination;
        let destination = ARect {
            left,
            top,
            right,
            bottom,
        };
        unsafe {
            ASurfaceTransaction_setGeometry(
                transaction.0.as_ptr(),
                control,
                &source,
                &destination,
                placement.transform,
            );
            ASurfaceTransaction_setBufferAlpha(transaction.0.as_ptr(), control, placement.alpha);
            ASurfaceTransaction_setZOrder(transaction.0.as_ptr(), control, placement.z_order);
            ASurfaceTransaction_setVisibility(transaction.0.as_ptr(), control, 1);
        }
    }

    /// The shown frame as its width, height and RGBA rows, read back through
    /// the GPU.
    pub fn snapshot(&self) -> io::Result<Option<(u32, u32, Vec<u8>)>> {
        let shown = self.shown.lock();
        let Some(frame) = shown.as_ref() else {
            return Ok(None);
        };
        Self::read(frame.hardware_buffer()?)
    }

    /// `buffer` as its width, height and RGBA rows, read back through the GPU.
    pub fn read(buffer: *mut AHardwareBuffer) -> io::Result<Option<(u32, u32, Vec<u8>)>> {
        let mut description = unsafe { std::mem::zeroed::<ndk_sys::AHardwareBuffer_Desc>() };
        unsafe { ndk_sys::AHardwareBuffer_describe(buffer, &mut description) };
        Ok(crate::java::Java::snapshot(buffer)?
            .map(|pixels| (description.width, description.height, pixels)))
    }

    /// Shows `frame` once its ready fence signals, releasing the frame it
    /// replaces once the display stops reading it.
    pub fn present(&self, frame: impl LayerBuffer + 'static) -> io::Result<()> {
        let mut frame: Box<dyn LayerBuffer> = Box::new(frame);
        let buffer = frame.hardware_buffer()?;
        let placement = *self.placement.lock();
        if placement.is_none() {
            frame.release(None);
            return Ok(());
        }
        let transaction = Transaction::new();
        unsafe {
            ASurfaceTransaction_setBuffer(
                transaction.0.as_ptr(),
                self.control.0.as_ptr(),
                buffer,
                frame.take_fence().map_or(-1, IntoRawFd::into_raw_fd),
            )
        };
        self.configure(&transaction, placement);
        let replaced = self.shown.lock().replace(frame);
        transaction.apply(Completion {
            control: self.control.clone(),
            replaced,
        });
        Ok(())
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        let transaction = Transaction::new();
        unsafe {
            ASurfaceTransaction_reparent(
                transaction.0.as_ptr(),
                self.control.0.as_ptr(),
                std::ptr::null_mut(),
            )
        };
        transaction.apply(Completion {
            control: self.control.clone(),
            replaced: self.shown.lock().take(),
        });
    }
}
