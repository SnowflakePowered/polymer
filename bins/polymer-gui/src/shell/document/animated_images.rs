use blitz_dom::node::{ElementData, ImageData, RasterImageData, SpecialElementData};
use blitz_dom::{BaseDocument, LocalName, NodeId, local_name};
use blitz_traits::net::Bytes;
use dashmap::{DashMap, DashSet};
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder as _, Frames};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use url::Url;

struct AnimatedImage {
    frames: Vec<(RasterImageData, Duration)>,
    period: Duration,
}

impl AnimatedImage {
    const MAX_BYTES: usize = 256 << 20;

    fn animated(bytes: &[u8]) -> bool {
        if bytes.starts_with(b"GIF8") {
            return Self::gif_frames(bytes) > 1;
        }
        if bytes.starts_with(b"\x89PNG") {
            return PngDecoder::new(Cursor::new(bytes))
                .and_then(|decoder| decoder.is_apng())
                .unwrap_or(false);
        }
        bytes.starts_with(b"RIFF")
            && bytes.get(8..12) == Some(b"WEBP")
            && WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|decoder| decoder.has_animation())
    }

    /// Counts image descriptors up to two by walking the GIF block structure
    /// without decompressing any frame.
    fn gif_frames(bytes: &[u8]) -> usize {
        let skip_blocks = |mut at: usize| {
            while let Some(&size) = bytes.get(at) {
                at += 1 + usize::from(size);
                if size == 0 {
                    return Some(at);
                }
            }
            None
        };
        let flags = bytes.get(10).copied().unwrap_or(0);
        let mut at = 13
            + if flags & 0x80 != 0 {
                3 << ((flags & 7) + 1)
            } else {
                0
            };
        let mut frames = 0;
        while frames < 2 {
            let next = match bytes.get(at) {
                Some(0x2c) => {
                    frames += 1;
                    let local = bytes.get(at + 9).copied().unwrap_or(0);
                    let table = if local & 0x80 != 0 {
                        3 << ((local & 7) + 1)
                    } else {
                        0
                    };
                    skip_blocks(at + 11 + table)
                }
                Some(0x21) => skip_blocks(at + 2),
                _ => None,
            };
            let Some(next) = next else { break };
            at = next;
        }
        frames
    }

    fn frames(bytes: &[u8]) -> Option<Frames<'_>> {
        if bytes.starts_with(b"GIF8") {
            return Some(GifDecoder::new(Cursor::new(bytes)).ok()?.into_frames());
        }
        if bytes.starts_with(b"\x89PNG") {
            let decoder = PngDecoder::new(Cursor::new(bytes)).ok()?;
            return Some(decoder.apng().ok()?.into_frames());
        }
        Some(WebPDecoder::new(Cursor::new(bytes)).ok()?.into_frames())
    }

    fn decode(decoded: Frames<'_>) -> Option<Self> {
        let mut frames = Vec::new();
        let (mut total, mut period) = (0, Duration::ZERO);
        for frame in decoded {
            let frame = frame.ok()?;
            let (numerator, denominator) = frame.delay().numer_denom_ms();
            let millis = numerator / denominator.max(1);
            let delay = Duration::from_millis(if millis <= 10 { 100 } else { millis.into() });
            let buffer = frame.into_buffer();
            total += buffer.len();
            if total > Self::MAX_BYTES {
                return None;
            }
            let (width, height) = buffer.dimensions();
            frames.push((
                RasterImageData::new(width, height, Arc::new(buffer.into_raw())),
                delay,
            ));
            period += delay;
        }
        (frames.len() > 1).then_some(Self { frames, period })
    }

    fn frame(&self, elapsed: Duration, timing: Timing) -> (&RasterImageData, Option<Duration>) {
        let (total, period) = (elapsed.as_nanos(), self.period.as_nanos());
        let iteration = (total / period) as u64;
        if timing.iterations > 0 && iteration >= timing.iterations {
            let last = if timing.reversed(timing.iterations - 1) {
                0
            } else {
                self.frames.len() - 1
            };
            return (&self.frames[last].0, None);
        }
        let at = Duration::from_nanos((total % period) as u64);
        let reversed = timing.reversed(iteration);
        let at = if reversed { self.period - at } else { at };
        let mut start = Duration::ZERO;
        for (image, delay) in &self.frames {
            let end = start + *delay;
            if (!reversed && at < end) || (reversed && at <= end) {
                return (image, Some(if reversed { at - start } else { end - at }));
            }
            start = end;
        }
        (&self.frames[0].0, Some(self.frames[0].1))
    }
}

#[derive(Clone, Copy)]
struct Timing {
    speed: f64,
    direction: Direction,
    iterations: u64,
}

#[derive(Clone, Copy)]
enum Direction {
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

impl Timing {
    fn of(element: &ElementData) -> Self {
        let attr = |name: &str| element.attr(LocalName::from(name));
        let direction = match attr("data-animation-direction") {
            Some("reverse") => Direction::Reverse,
            Some("alternate") => Direction::Alternate,
            Some("alternateReverse") => Direction::AlternateReverse,
            _ => Direction::Normal,
        };
        let number = |name| attr(name).and_then(|value| value.trim().parse::<f64>().ok());
        Self {
            speed: number("data-animation-speed")
                .filter(|speed| speed.is_finite() && *speed > 0.0)
                .map_or(1.0, |speed| speed.clamp(0.01, 100.0)),
            direction,
            iterations: number("data-animation-iterations")
                .filter(|count| count.is_finite() && *count >= 1.0)
                .map_or(0, |count| count.min(u32::MAX.into()) as u64),
        }
    }

    fn reversed(self, iteration: u64) -> bool {
        match self.direction {
            Direction::Normal => false,
            Direction::Reverse => true,
            Direction::Alternate => iteration % 2 == 1,
            Direction::AlternateReverse => iteration.is_multiple_of(2),
        }
    }
}

struct Source {
    bytes: Bytes,
    image: Option<Arc<AnimatedImage>>,
    decoding: bool,
    shown: Instant,
}

/// Animated GIF, PNG and WebP images the shell has fetched, keyed by the URL
/// Blitz requested them under. Blitz decodes only their first frame. Frames
/// are decoded while an element shows the image and dropped some time after
/// none does.
pub(super) struct AnimatedSources {
    sources: DashMap<String, Source>,
    frames: DashSet<u64>,
    ready: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl AnimatedSources {
    const KEEP: Duration = Duration::from_secs(5);

    pub(super) fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            sources: DashMap::new(),
            frames: DashSet::new(),
            ready: AtomicBool::new(false),
            wake: Box::new(wake),
        }
    }

    pub(super) fn observe(&self, url: &str, bytes: &Bytes) {
        if self.sources.contains_key(url) || !AnimatedImage::animated(bytes) {
            return;
        }
        self.sources.insert(
            url.to_owned(),
            Source {
                bytes: bytes.clone(),
                image: None,
                decoding: false,
                shown: Instant::now(),
            },
        );
        self.ready.store(true, Ordering::Release);
        (self.wake)();
    }

    /// Whether `blob` is a frame of an animated image, which changes every
    /// frame and so is never worth a reduced level.
    pub(super) fn is_frame(&self, blob: u64) -> bool {
        self.frames.contains(&blob)
    }

    pub(super) fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    fn image(self: &Arc<Self>, url: &str, now: Instant) -> Option<Arc<AnimatedImage>> {
        let mut source = self.sources.get_mut(url)?;
        source.shown = now;
        if source.image.is_none() && !source.decoding {
            source.decoding = true;
            let (sources, url, bytes) = (self.clone(), url.to_owned(), source.bytes.clone());
            rayon::spawn(move || sources.decoded(url, &bytes));
        }
        source.image.clone()
    }

    fn decoded(&self, url: String, bytes: &Bytes) {
        let image = AnimatedImage::frames(bytes)
            .and_then(AnimatedImage::decode)
            .map(Arc::new);
        let Some(mut source) = self.sources.get_mut(&url) else {
            return;
        };
        source.decoding = false;
        let Some(image) = image else {
            drop(source);
            self.sources.remove(&url);
            return;
        };
        for (frame, _) in &image.frames {
            self.frames.insert(frame.data.id());
        }
        source.image = Some(image);
        drop(source);
        self.ready.store(true, Ordering::Release);
        (self.wake)();
    }

    fn evict(&self, now: Instant) {
        for mut source in self.sources.iter_mut() {
            if now.duration_since(source.shown) < Self::KEEP {
                continue;
            }
            if let Some(image) = source.image.take() {
                for (frame, _) in &image.frames {
                    self.frames.remove(&frame.data.id());
                }
            }
        }
    }
}

/// Plays the animated images a document shows, each timed from when its
/// element first showed it.
pub(super) struct AnimatedImages {
    sources: Arc<AnimatedSources>,
    playing: HashMap<(NodeId, String), Instant>,
    nodes: Vec<NodeId>,
    base: Option<Url>,
}

impl AnimatedImages {
    pub(super) fn new(sources: Arc<AnimatedSources>, base_url: &str) -> Self {
        Self {
            sources,
            playing: HashMap::new(),
            nodes: Vec::new(),
            base: Url::parse(base_url).ok(),
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.sources.ready()
    }

    /// Shows the current frame of every animated image in `document`, and
    /// returns when the next frame is due. `changed` says the document's
    /// elements or styles may have changed since the last call.
    pub(super) fn advance(
        &mut self,
        document: &mut BaseDocument,
        changed: bool,
    ) -> Option<Instant> {
        let now = Instant::now();
        self.sources.evict(now);
        if self.sources.sources.is_empty() {
            return None;
        }
        if self.sources.ready.swap(false, Ordering::AcqRel) || changed {
            self.nodes = self.find(document);
        }
        let mut next = None::<Instant>;
        let mut seen = HashSet::new();
        for &id in &self.nodes.clone() {
            let Some(element) = document
                .get_node_mut(id)
                .and_then(|node| node.element_data_mut())
            else {
                continue;
            };
            for (url, image) in self.urls(element) {
                let key = (id, url);
                let started = *self.playing.entry(key.clone()).or_insert(now);
                let Some(animation) = self.sources.image(&key.1, now) else {
                    continue;
                };
                seen.insert(key);
                let timing = Timing::of(element);
                let (frame, remaining) =
                    animation.frame(now.duration_since(started).mul_f64(timing.speed), timing);
                if let Some(remaining) = remaining {
                    let due = now + remaining.div_f64(timing.speed);
                    next = Some(next.map_or(due, |next| next.min(due)));
                }
                Self::show(element, image, frame.clone());
            }
        }
        self.playing.retain(|key, _| seen.contains(key));
        next
    }

    fn find(&self, document: &BaseDocument) -> Vec<NodeId> {
        document
            .tree()
            .iter()
            .filter(|(_, node)| {
                node.element_data()
                    .is_some_and(|element| !self.urls(element).is_empty())
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// The animated image URLs `element` shows, each with where it shows it:
    /// a background layer, a mask layer, or (with `None`) its `<img>` content.
    fn urls(&self, element: &ElementData) -> Vec<(String, Option<(bool, usize)>)> {
        let animated = |url: &str| self.sources.sources.contains_key(url);
        let layers = |images: &[Option<blitz_dom::node::ImageResourceData>], mask: bool| {
            images
                .iter()
                .enumerate()
                .filter_map(|(index, layer)| {
                    let url = layer.as_ref()?.url.as_str();
                    animated(url).then(|| (url.to_owned(), Some((mask, index))))
                })
                .collect::<Vec<_>>()
        };
        let mut urls = layers(&element.background_images, false);
        urls.extend(layers(&element.mask_images, true));
        if matches!(element.special_data, SpecialElementData::Image(_))
            && let Some(source) = element.attr(local_name!("src")).and_then(|source| {
                Url::options()
                    .base_url(self.base.as_ref())
                    .parse(source)
                    .ok()
            })
            && animated(source.as_str())
        {
            urls.push((source.into(), None));
        }
        urls
    }

    fn show(element: &mut ElementData, slot: Option<(bool, usize)>, frame: RasterImageData) {
        let image = match slot {
            Some((false, index)) => element.background_images.get_mut(index),
            Some((true, index)) => element.mask_images.get_mut(index),
            None => {
                if let SpecialElementData::Image(image) = &mut element.special_data {
                    **image = ImageData::Raster(frame);
                }
                return;
            }
        };
        if let Some(Some(layer)) = image {
            layer.image = ImageData::Raster(frame);
        }
    }
}
