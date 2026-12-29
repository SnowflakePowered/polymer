use super::ShaderViewport;
use std::time::{Duration, Instant};

const SETTLE_FRAMES: u32 = 120;
const IDLE_FRAME: Duration = Duration::from_millis(100);

/// Frame timing a shader preset sees for one draw.
pub struct ShaderFrame {
    pub count: usize,
    pub clear_history: bool,
    pub frametime_delta: u32,
    pub frames_per_second: f32,
}

/// Advances a filter chain's frame count and timing from guest frames, and
/// keeps redrawing while a chain converges after its history is cleared.
pub struct ShaderClock {
    frame_count: usize,
    fresh: bool,
    settle: u32,
    last_frame: Option<Instant>,
    frame_delta: Duration,
}

impl Default for ShaderClock {
    fn default() -> Self {
        Self {
            frame_count: 0,
            fresh: true,
            settle: 0,
            last_frame: None,
            frame_delta: Duration::ZERO,
        }
    }
}

impl ShaderClock {
    pub fn settling(&self) -> bool {
        self.settle > 0
            && self
                .last_frame
                .is_none_or(|last| last.elapsed() >= IDLE_FRAME)
    }

    pub fn clear_history(&mut self) {
        self.fresh = true;
    }

    pub fn advance(&mut self, carried: bool) -> ShaderFrame {
        let clear_history = std::mem::take(&mut self.fresh);
        if clear_history {
            self.settle = SETTLE_FRAMES;
        }
        if carried {
            let now = Instant::now();
            if let Some(last) = self.last_frame.replace(now) {
                self.frame_delta = now - last;
            }
        }
        if carried || self.settle > 0 {
            self.frame_count += 1;
        }
        self.settle = self.settle.saturating_sub(1);
        let seconds = self.frame_delta.as_secs_f32();
        ShaderFrame {
            count: self.frame_count,
            clear_history,
            frametime_delta: self.frame_delta.as_millis() as u32,
            frames_per_second: if seconds > 0.0 { seconds.recip() } else { 1.0 },
        }
    }
}

/// Finds where a filter chain draws its input by running it over a black
/// input, with and without a white rectangle inset from its edges.
pub struct ShaderProbe;

impl ShaderProbe {
    pub const INPUT: (u32, u32) = (640, 480);
    pub const OUTPUT: (u32, u32) = (1920, 1080);
    pub const INSET: f32 = 0.1;
    pub const FRAMES: usize = 4;
    pub const FIRST_FRAME: usize = 1 << 20;
    const STRETCHED_WIDTH: f32 = 0.7;

    /// The input rectangle lit by the probe, in input pixels.
    pub fn inset(input: (u32, u32)) -> [u32; 4] {
        [
            (input.0 as f32 * Self::INSET) as u32,
            (input.1 as f32 * Self::INSET) as u32,
            (input.0 as f32 * (1.0 - Self::INSET)) as u32,
            (input.1 as f32 * (1.0 - Self::INSET)) as u32,
        ]
    }

    /// The normalized output bounds that respond at full strength to the
    /// inset rectangle, or `None` when the output ignores its input. Both
    /// frames are tightly packed four-byte pixels with colour first.
    pub fn bounds(dark: &[u8], lit: &[u8], output: (u32, u32)) -> Option<[f32; 4]> {
        let (width, height) = (output.0 as usize, output.1 as usize);
        let response = |index: usize| {
            (0..3)
                .map(|channel| {
                    u16::from(lit[index * 4 + channel].saturating_sub(dark[index * 4 + channel]))
                })
                .max()
                .unwrap_or_default()
        };
        let strongest = (0..width * height).map(response).max().unwrap_or_default();
        if strongest < 16 {
            return None;
        }
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        for index in (0..width * height).filter(|&index| response(index) * 10 >= strongest * 9) {
            let (x, y) = (index % width, index / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        Some([
            left as f32 / width as f32,
            top as f32 / height as f32,
            right as f32 / width as f32,
            bottom as f32 / height as f32,
        ])
    }

    /// Whether a preset places the image inside its viewport itself, from
    /// how widely it responds to a 4:3 input inside a 16:9 viewport.
    pub fn viewport(bounds: Option<[f32; 4]>) -> ShaderViewport {
        match bounds {
            Some([left, _, right, _]) if right - left < Self::STRETCHED_WIDTH => {
                ShaderViewport::Element
            }
            _ => ShaderViewport::Content,
        }
    }

    /// Where an `element` preset draws a canvas-sized input, in output pixels.
    pub fn content(bounds: Option<[f32; 4]>, output: (u32, u32)) -> Option<[f32; 4]> {
        let grow = 0.5 / (1.0 - 2.0 * Self::INSET);
        bounds.map(|[left, top, right, bottom]| {
            let (x, y) = ((left + right) * 0.5, (top + bottom) * 0.5);
            let (width, height) = ((right - left) * grow, (bottom - top) * grow);
            [
                (x - width) * output.0 as f32,
                (y - height) * output.1 as f32,
                (x + width) * output.0 as f32,
                (y + height) * output.1 as f32,
            ]
        })
    }
}

const MAXIMUM_CANVAS: f32 = 4096.0;

/// The surfaces a shader composes, stitched at their native density into a
/// canvas, and the output box the shader draws into, in presenter pixels.
pub struct ShaderCanvas {
    pub plan: super::CompositingPlan,
    pub canvas: (u32, u32),
    pub viewport: [f32; 4],
    pub output: (u32, u32),
}

impl ShaderCanvas {
    /// `native_scale` is the native pixels per composed pixel of the densest surface.
    pub fn new(
        plan: &super::CompositingPlan,
        native_scale: f32,
        extent: (u32, u32),
        viewport: ShaderViewport,
    ) -> Option<Self> {
        let content = plan
            .placements()
            .map(|placement| placement.content.destination)
            .filter(|[left, top, right, bottom]| right > left && bottom > top)
            .reduce(|[l0, t0, r0, b0], [l1, t1, r1, b1]| {
                [l0.min(l1), t0.min(t1), r0.max(r1), b0.max(b1)]
            })?;
        let (width, height) = (content[2] - content[0], content[3] - content[1]);
        let scale = native_scale.min(MAXIMUM_CANVAS / width.max(height));
        let (canvas, x_scale, y_scale) =
            match plan.placements().find_map(|p| p.content.shader_input) {
                Some([w, h]) if w > 0 && h > 0 && w.max(h) as f32 <= MAXIMUM_CANVAS => {
                    ((w, h), w as f32 / width, h as f32 / height)
                }
                _ => (
                    (
                        (width * scale).ceil().max(1.0) as u32,
                        (height * scale).ceil().max(1.0) as u32,
                    ),
                    scale,
                    scale,
                ),
            };
        let viewport = match viewport {
            ShaderViewport::Content => content,
            ShaderViewport::Element => [0.0, 0.0, extent.0 as f32, extent.1 as f32],
        };
        let stitched = plan
            .placements()
            .map(|placement| {
                let mut placement = *placement;
                let [left, top, right, bottom] = placement.content.destination;
                placement.content.destination = [
                    (left - content[0]) * x_scale,
                    (top - content[1]) * y_scale,
                    (right - content[0]) * x_scale,
                    (bottom - content[1]) * y_scale,
                ];
                placement.corner_radius *= x_scale.min(y_scale);
                placement
            })
            .collect();
        Some(Self {
            plan: super::CompositingPlan::new(plan.clear_color(), stitched),
            canvas,
            viewport,
            output: (
                (viewport[2] - viewport[0]).round().max(1.0) as u32,
                (viewport[3] - viewport[1]).round().max(1.0) as u32,
            ),
        })
    }
}
