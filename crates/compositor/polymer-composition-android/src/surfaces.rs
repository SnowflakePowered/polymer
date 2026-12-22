use crate::shading::{Gpu, Member, Shaded};
use ndk::native_window::NativeWindow;
use polymer_composition::{ShaderContent, ShaderControl, SurfaceGroupLayout, SurfaceLayer};
use polymer_consumer_android::{ImageStream, Layer, Placement};
use polymer_ipc::StreamReady;
use polymer_protocol::FrameReady;
use polymer_renderer::{Extent, ReceivedSurface, SurfaceContent};
use polymer_surface::{RgbaScreenshot, SurfaceOffer};
use std::{
    collections::{HashMap, hash_map::Entry},
    error::Error,
    ffi::CString,
    sync::{Arc, mpsc},
};

/// Where a box of guest screens shows in the window: its destination, the
/// extent its layout places screens in, and its opacity and stacking.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    destination: [f32; 4],
    extent: Extent,
    pub opacity: f32,
    pub z_order: i32,
}

impl Area {
    /// Guest layers sit beneath the window's own buffer, in scene order, and
    /// show through where the presenter leaves the window transparent.
    fn new(layer: &SurfaceLayer, extent: Extent) -> Self {
        Self {
            destination: layer.placement.destination,
            extent,
            opacity: layer.placement.opacity,
            z_order: layer.z_order.saturating_sub(i32::MAX),
        }
    }

    /// The window itself, for a screen its scene layer places directly.
    fn window(layer: &SurfaceLayer) -> Self {
        Self {
            destination: [0.0, 0.0, 1.0, 1.0],
            extent: Extent::new(1, 1),
            opacity: 1.0,
            z_order: layer.z_order.saturating_sub(i32::MAX),
        }
    }

    /// Maps a rectangle in the box's layout pixels to window pixels.
    pub fn map(&self, [left, top, right, bottom]: [f32; 4]) -> [i32; 4] {
        let [x, y, x1, y1] = self.destination;
        let horizontal = (x1 - x) / self.extent.width.max(1) as f32;
        let vertical = (y1 - y) / self.extent.height.max(1) as f32;
        [
            (x + left * horizontal).round() as i32,
            (y + top * vertical).round() as i32,
            (x + right * horizontal).round() as i32,
            (y + bottom * vertical).round() as i32,
        ]
    }
}

struct Stream {
    images: Arc<ImageStream>,
    layer: Option<Layer>,
    stream: StreamReady,
    quarter_turns: u8,
    group: Option<u64>,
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

    fn placement(&self, content: &SurfaceContent, area: &Area) -> Placement {
        Placement {
            source: self.source(content.source),
            destination: area.map(content.destination),
            transform: Self::TRANSFORMS[usize::from(self.quarter_turns % 4)],
            alpha: area.opacity * content.opacity,
            z_order: area.z_order,
        }
    }

    fn member(&self) -> Member {
        Member {
            surface_id: self.stream.surface_id.0,
            width: self.stream.width,
            height: self.stream.height,
            quarter_turns: self.quarter_turns,
        }
    }
}

/// Guest screens shown directly: each stream's newest image goes to its own
/// surface-control child of the window, so the hardware composer can scan it
/// out without a copy. A shaded group, or a shaded screen alone, shows its
/// preset's output on a layer of its own instead.
pub(crate) struct Surfaces {
    streams: HashMap<u64, Stream>,
    layers: Vec<SurfaceLayer>,
    layouts: HashMap<u64, SurfaceGroupLayout>,
    backdrops: HashMap<u64, Layer>,
    shaded: HashMap<u64, Shaded>,
    window: Option<NativeWindow>,
    wake: Arc<dyn Fn() + Send + Sync>,
    contents: (mpsc::Sender<ShaderContent>, mpsc::Receiver<ShaderContent>),
}

impl Surfaces {
    pub fn new(window: NativeWindow, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            streams: HashMap::new(),
            layers: Vec::new(),
            layouts: HashMap::new(),
            backdrops: HashMap::new(),
            shaded: HashMap::new(),
            window: Some(window),
            wake,
            contents: mpsc::channel(),
        }
    }

    pub fn matches(offer: &SurfaceOffer) -> bool {
        offer.image_stream().is_some()
    }

    pub fn import(
        &mut self,
        offer: &SurfaceOffer,
        quarter_turns: u8,
        group: Option<u64>,
    ) -> Result<(), Box<dyn Error>> {
        let images = offer
            .image_stream()
            .ok_or("the stream has no image reader")?;
        let connection = offer.connection_id();
        let layer = self
            .window
            .as_ref()
            .map(|window| Self::layer(window, connection))
            .transpose()?;
        self.streams.insert(
            connection,
            Stream {
                images,
                layer,
                stream: *offer.stream(),
                quarter_turns,
                group,
                pending: None,
                received: None,
            },
        );
        self.place_all();
        Ok(())
    }

    fn layer(window: &NativeWindow, id: u64) -> Result<Layer, Box<dyn Error>> {
        Self::named(window, &format!("polymer-surface-{id}"))
    }

    fn named(window: &NativeWindow, name: &str) -> Result<Layer, Box<dyn Error>> {
        let name = CString::new(name)?;
        // SAFETY: the compositor suspends its surfaces before it releases
        // the window they are children of.
        Ok(unsafe { Layer::new(window.ptr().cast(), &name)? })
    }

    /// Drops every layer with the native window they are children of.
    pub fn suspend(&mut self) {
        self.window = None;
        self.backdrops.clear();
        for stream in self.streams.values_mut() {
            stream.layer = None;
        }
        for shaded in self.shaded.values_mut() {
            shaded.layer = None;
        }
    }

    pub fn resume(&mut self, window: &NativeWindow) -> Result<(), Box<dyn Error>> {
        for (&connection, stream) in self.streams.iter_mut() {
            stream.layer = Some(Self::layer(window, connection)?);
        }
        for (&id, shaded) in self.shaded.iter_mut() {
            shaded.layer = Some(Self::layer(window, id)?);
        }
        self.window = Some(window.clone());
        self.place_all();
        Ok(())
    }

    pub fn remove(&mut self, connection: u64) {
        if self.streams.remove(&connection).is_none() {
            return;
        }
        self.shaded.remove(&connection);
        self.layouts.remove(&connection);
        for shaded in self.shaded.values_mut() {
            shaded.forget(connection);
        }
    }

    pub fn clear(&mut self) {
        self.backdrops.clear();
        self.shaded.clear();
        self.layouts.clear();
        self.streams.clear();
    }

    pub fn arrange(&mut self, id: u64, layout: SurfaceGroupLayout) {
        self.layouts.insert(id, layout);
        if let Some(shaded) = self.shaded.get_mut(&id) {
            shaded.arranged();
        }
        self.place_all();
    }

    /// The group, or the lone shaded stream, whose layout places `connection`.
    fn presenter(&self, connection: u64) -> Option<u64> {
        let stream = self.streams.get(&connection)?;
        stream
            .group
            .or_else(|| self.layouts.contains_key(&connection).then_some(connection))
    }

    fn area(&self, presenter: u64) -> Option<Area> {
        let layout = self.layouts.get(&presenter)?;
        let layer = self
            .layers
            .iter()
            .find(|layer| layer.connection == presenter)?;
        Some(Area::new(layer, layout.extent))
    }

    pub fn control_shader(&mut self, id: u64, control: ShaderControl) -> bool {
        if let ShaderControl::Detach = control {
            self.shaded.remove(&id);
            if self
                .streams
                .get(&id)
                .is_some_and(|stream| stream.group.is_none())
            {
                self.layouts.remove(&id);
            }
            let _ = self.contents.0.send(ShaderContent {
                presenter: id,
                content: None,
            });
            self.place_all();
            return true;
        }
        let known = self.streams.contains_key(&id)
            || self.streams.values().any(|stream| stream.group == Some(id));
        if !known {
            return false;
        }
        let shaded = match self.shaded.entry(id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let created = Gpu::shared().map_err(Into::into).and_then(|gpu| {
                    Shaded::new(gpu, id, self.wake.clone(), self.contents.0.clone())
                });
                let mut shaded = match created {
                    Ok(shaded) => shaded,
                    Err(error) => {
                        tracing::error!("polymer: shading is unavailable: {error}");
                        return false;
                    }
                };
                match self
                    .window
                    .as_ref()
                    .map(|window| Self::layer(window, id))
                    .transpose()
                {
                    Ok(layer) => shaded.layer = layer,
                    Err(error) => {
                        tracing::error!("polymer: creating a shaded layer failed: {error}")
                    }
                }
                entry.insert(shaded)
            }
        };
        shaded.control(control);
        true
    }

    pub fn try_shader_content(&self) -> Option<ShaderContent> {
        self.contents.1.try_recv().ok()
    }

    pub fn set_latest(&mut self, connection: u64, frame: FrameReady) {
        if let Some(stream) = self.streams.get_mut(&connection) {
            stream.pending = Some(frame);
        }
    }

    pub fn pending(&self) -> bool {
        self.streams.values().any(|stream| stream.pending.is_some())
            || self.shaded.values().any(Shaded::pending)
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
        self.place_all();
    }

    /// Places each stream's layer from its presenter's layout, or from its
    /// own scene layer, hiding screens a shaded presenter shows instead.
    /// Each presenter's box is black wherever its screens leave it uncovered.
    fn place_all(&mut self) {
        self.backdrops.retain(|id, _| self.layouts.contains_key(id));
        let ids = self.layouts.keys().copied().collect::<Vec<_>>();
        for id in ids {
            let area = self.area(id);
            let backdrop = match (self.backdrops.entry(id), &self.window) {
                (Entry::Occupied(entry), _) => entry.into_mut(),
                (Entry::Vacant(entry), Some(window)) => {
                    match Self::named(window, &format!("polymer-backdrop-{id}")) {
                        Ok(layer) => entry.insert(layer),
                        Err(error) => {
                            tracing::error!("polymer: creating a surface backdrop failed: {error}");
                            continue;
                        }
                    }
                }
                (Entry::Vacant(_), None) => continue,
            };
            backdrop.fill(area.map(|area| {
                let extent = self.layouts[&id].extent;
                let destination = area.map([0.0, 0.0, extent.width as f32, extent.height as f32]);
                Placement {
                    source: [
                        0,
                        0,
                        destination[2] - destination[0],
                        destination[3] - destination[1],
                    ],
                    destination,
                    transform: 0,
                    alpha: area.opacity,
                    z_order: area.z_order.saturating_sub(1),
                }
            }));
        }
        for (&connection, stream) in &self.streams {
            let Some(layer) = &stream.layer else {
                continue;
            };
            let placement = match self.presenter(connection) {
                Some(presenter) if self.shaded.get(&presenter).is_some_and(Shaded::active) => None,
                Some(presenter) => self.area(presenter).and_then(|area| {
                    let member = self.layouts[&presenter]
                        .members
                        .iter()
                        .find(|member| member.connection == connection)?;
                    Some(stream.placement(&member.placement, &area))
                }),
                None => self
                    .layers
                    .iter()
                    .find(|layer| layer.connection == connection)
                    .map(|layer| stream.placement(&layer.placement, &Area::window(layer))),
            };
            layer.place(placement);
        }
        let areas = self
            .shaded
            .keys()
            .map(|&id| (id, self.area(id)))
            .collect::<Vec<_>>();
        for (id, area) in areas {
            if let Some(shaded) = self.shaded.get_mut(&id) {
                shaded.place(area);
            }
        }
    }

    /// The stream's newest frame, turned as the layer turns it on screen.
    pub fn snapshot(&self, connection: u64) -> Result<Option<RgbaScreenshot>, Box<dyn Error>> {
        let Some(stream) = self.streams.get(&connection) else {
            return Ok(None);
        };
        let held = self
            .presenter(connection)
            .and_then(|presenter| self.shaded.get(&presenter))
            .and_then(|shaded| shaded.input(connection));
        let read = match held {
            Some(frame) => Layer::read(frame.hardware_buffer()?)?,
            None => stream
                .layer
                .as_ref()
                .map(Layer::snapshot)
                .transpose()?
                .flatten(),
        };
        let Some((width, height, pixels)) = read else {
            return Ok(None);
        };
        let (w, h) = (width as usize, height as usize);
        if pixels.len() != w * h * 4 {
            return Err(
                format!("a {width}x{height} frame read back {} bytes", pixels.len()).into(),
            );
        }
        let clockwise = (4 - stream.quarter_turns % 4) % 4;
        if clockwise == 0 {
            return Ok(Some(RgbaScreenshot {
                width,
                height,
                pixels,
            }));
        }
        let turned_width = if clockwise == 2 { w } else { h };
        let mut turned = vec![0; pixels.len()];
        for y in 0..h {
            for x in 0..w {
                let (tx, ty) = match clockwise {
                    1 => (h - 1 - y, x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (y, w - 1 - x),
                };
                let to = (ty * turned_width + tx) * 4;
                turned[to..to + 4].copy_from_slice(&pixels[(y * w + x) * 4..][..4]);
            }
        }
        let (width, height) = if clockwise == 2 {
            (width, height)
        } else {
            (height, width)
        };
        Ok(Some(RgbaScreenshot {
            width,
            height,
            pixels: turned,
        }))
    }

    /// Shows every stream's newest image, directly or through its presenter's
    /// preset; true when any changed.
    pub fn present(&mut self) -> Result<bool, Box<dyn Error>> {
        let mut installed = false;
        for shaded in self.shaded.values_mut() {
            installed |= shaded.install();
        }
        if installed {
            self.place_all();
        }
        let mut presented = false;
        let connections = self.streams.keys().copied().collect::<Vec<_>>();
        for connection in connections {
            let presenter = self.presenter(connection);
            let Some(stream) = self.streams.get_mut(&connection) else {
                continue;
            };
            let Some(frame) = stream.pending.take() else {
                continue;
            };
            stream.received = Some(frame);
            let Some(image) = stream.images.take() else {
                continue;
            };
            let shaded = presenter
                .and_then(|presenter| self.shaded.get_mut(&presenter))
                .filter(|shaded| shaded.active());
            match (shaded, &stream.layer) {
                (Some(shaded), _) => shaded.feed(connection, image),
                (None, Some(layer)) => {
                    layer.present(image)?;
                    presented = true;
                }
                (None, None) => image.release(None),
            }
        }
        let members = self
            .streams
            .iter()
            .map(|(&connection, stream)| (connection, stream.member()))
            .collect::<HashMap<_, _>>();
        for (id, shaded) in &mut self.shaded {
            presented |= shaded.present(self.layouts.get(id), &members)?;
        }
        Ok(presented)
    }
}
