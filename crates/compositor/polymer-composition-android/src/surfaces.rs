use polymer_composition::SurfaceLayer;
use polymer_consumer_android::{ImageStream, Layer, Placement};
use polymer_ipc::StreamReady;
use polymer_protocol::FrameReady;
use polymer_renderer::ReceivedSurface;
use polymer_surface::SurfaceOffer;
use std::{collections::HashMap, error::Error, ffi::CString, ptr::NonNull, sync::Arc};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

struct Stream {
    images: Arc<ImageStream>,
    layer: Option<Layer>,
    stream: StreamReady,
    quarter_turns: u8,
    pending: Option<FrameReady>,
    received: Option<FrameReady>,
}

impl Stream {
    /// `ANATIVEWINDOW_TRANSFORM_*` for a clockwise quarter-turn count.
    const TRANSFORMS: [i32; 4] = [0, 7, 3, 4];

    /// Maps a normalized source rectangle in the turned image back to buffer
    /// pixels.
    fn source(&self, [left, top, right, bottom]: [f32; 4]) -> [i32; 4] {
        let [x0, y0, x1, y1] = match self.quarter_turns % 4 {
            1 => [1.0 - bottom, left, 1.0 - top, right],
            2 => [1.0 - right, 1.0 - bottom, 1.0 - left, 1.0 - top],
            3 => [top, 1.0 - right, bottom, 1.0 - left],
            _ => [left, top, right, bottom],
        };
        let (width, height) = (self.stream.width as f32, self.stream.height as f32);
        [
            (x0 * width).round() as i32,
            (y0 * height).round() as i32,
            (x1 * width).round() as i32,
            (y1 * height).round() as i32,
        ]
    }

    fn placement(&self, layer: &SurfaceLayer) -> Placement {
        let [left, top, right, bottom] = layer.placement.destination;
        Placement {
            source: self.source(layer.placement.source),
            destination: [
                left.round() as i32,
                top.round() as i32,
                right.round() as i32,
                bottom.round() as i32,
            ],
            transform: Self::TRANSFORMS[usize::from(self.quarter_turns % 4)],
            alpha: layer.placement.opacity,
            z_order: layer.z_order,
        }
    }
}

/// Guest screens shown directly: each stream's newest image goes to its own
/// surface-control child of the window, so the hardware composer can scan it
/// out without a copy.
pub(crate) struct Surfaces {
    streams: HashMap<u64, Stream>,
    layers: Vec<SurfaceLayer>,
}

impl Surfaces {
    pub fn new() -> Self {
        Self {
            streams: HashMap::new(),
            layers: Vec::new(),
        }
    }

    pub fn matches(offer: &SurfaceOffer) -> bool {
        offer.image_stream().is_some()
    }

    pub fn import(
        &mut self,
        window: &Window,
        offer: &SurfaceOffer,
        quarter_turns: u8,
    ) -> Result<(), Box<dyn Error>> {
        let images = offer
            .image_stream()
            .ok_or("the stream has no image reader")?;
        let connection = offer.connection_id();
        let layer = Self::layer(window, connection)?;
        self.streams.insert(
            connection,
            Stream {
                images,
                layer: Some(layer),
                stream: *offer.stream(),
                quarter_turns,
                pending: None,
                received: None,
            },
        );
        self.place_stream(connection);
        Ok(())
    }

    fn layer(window: &Window, connection: u64) -> Result<Layer, Box<dyn Error>> {
        let RawWindowHandle::AndroidNdk(handle) = window.window_handle()?.as_raw() else {
            return Err("the window is not a native Android window".into());
        };
        let name = CString::new(format!("polymer-surface-{connection}"))?;
        // SAFETY: the compositor drops its surfaces before its window, and
        // suspends them before the native window is destroyed.
        Ok(unsafe { Layer::new(NonNull::cast(handle.a_native_window), &name)? })
    }

    /// Drops every layer with the native window they are children of.
    pub fn suspend(&mut self) {
        for stream in self.streams.values_mut() {
            stream.layer = None;
        }
    }

    pub fn resume(&mut self, window: &Window) -> Result<(), Box<dyn Error>> {
        for (&connection, stream) in self.streams.iter_mut() {
            stream.layer = Some(Self::layer(window, connection)?);
        }
        let connections = self.streams.keys().copied().collect::<Vec<_>>();
        for connection in connections {
            self.place_stream(connection);
        }
        Ok(())
    }

    pub fn remove(&mut self, connection: u64) {
        self.streams.remove(&connection);
    }

    pub fn clear(&mut self) {
        self.streams.clear();
    }

    pub fn set_latest(&mut self, connection: u64, frame: FrameReady) {
        if let Some(stream) = self.streams.get_mut(&connection) {
            stream.pending = Some(frame);
        }
    }

    pub fn pending(&self) -> bool {
        self.streams.values().any(|stream| stream.pending.is_some())
    }

    pub fn received(&self, connection: u64) -> Vec<ReceivedSurface> {
        self.streams
            .get(&connection)
            .and_then(|stream| {
                Some(ReceivedSurface {
                    connection,
                    surface_id: stream.stream.surface_id.0,
                    target_window: stream.stream.source_window,
                    image_extent: polymer_renderer::renderer::image_extent(
                        stream.stream.width,
                        stream.stream.height,
                        stream.quarter_turns,
                    ),
                    quarter_turns: stream.quarter_turns,
                    flip_y: false,
                    frame: stream.received?,
                })
            })
            .into_iter()
            .collect()
    }

    pub fn layers(&self) -> &[SurfaceLayer] {
        &self.layers
    }

    pub fn place(&mut self, layers: &[SurfaceLayer]) {
        self.layers = layers.to_vec();
        let connections = self.streams.keys().copied().collect::<Vec<_>>();
        for connection in connections {
            self.place_stream(connection);
        }
    }

    fn place_stream(&self, connection: u64) {
        let Some((stream, layer)) = self
            .streams
            .get(&connection)
            .and_then(|stream| Some((stream, stream.layer.as_ref()?)))
        else {
            return;
        };
        let placement = self
            .layers
            .iter()
            .find(|layer| layer.connection == connection)
            .map(|layer| stream.placement(layer));
        layer.place(placement);
    }

    /// Shows every stream's newest image; true when any changed.
    pub fn present(&mut self) -> Result<bool, Box<dyn Error>> {
        let mut presented = false;
        for stream in self.streams.values_mut() {
            let Some(frame) = stream.pending.take() else {
                continue;
            };
            stream.received = Some(frame);
            let image = stream.images.take();
            if let (Some(image), Some(layer)) = (image, &stream.layer) {
                layer.present(image)?;
                presented = true;
            }
        }
        Ok(presented)
    }
}
