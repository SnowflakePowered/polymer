use polymer_platform_macos::{performance_counter, performance_frequency};
use polymer_renderer::CompositingPlan;
use polymer_renderer::egui::EguiPainter;
use polymer_renderer_metal::MetalCompositor;
use polymer_renderer_metal::MetalEguiPainter;
use polymer_statistics::RecorderHandle;
use std::{
    error::Error,
    ops::{Deref, DerefMut},
};

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::MTLDevice;
use polymer_composition::overlay::{OverlayBackdrop, OverlayFrame, OverlayState};
use winit::window::Window;
pub(crate) struct EguiOverlay {
    painter: MetalEguiPainter,
    compositor: MetalCompositor,
    state: OverlayState,
    pending: Option<OverlayFrame>,
    backdrop: Option<Option<OverlayBackdrop>>,
}
impl Deref for EguiOverlay {
    type Target = OverlayState;
    fn deref(&self) -> &OverlayState {
        &self.state
    }
}
impl DerefMut for EguiOverlay {
    fn deref_mut(&mut self) -> &mut OverlayState {
        &mut self.state
    }
}
impl EguiOverlay {
    pub(crate) fn new(
        window: &Window,
        recorder: RecorderHandle,
        device: Retained<ProtocolObject<dyn MTLDevice>>,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        debug: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let size = window.inner_size();
        let mut compositor = MetalCompositor::for_layer(
            device,
            polymer_renderer::Extent::new(size.width.max(1), size.height.max(1)),
        )?;
        compositor.set_wake(wake);
        let painter = MetalEguiPainter::default();
        let mut overlay = Self {
            painter,
            compositor,
            pending: None,
            backdrop: None,
            state: OverlayState::new(
                window,
                recorder,
                "Metal/Core Animation",
                "metal",
                performance_frequency().unwrap_or(1),
                performance_counter,
                debug,
            ),
        };
        overlay.state.enable_native_glass();
        Ok(overlay)
    }
    /// The scrim and glass panes, in physical pixels, of the last frame
    /// prepared, once; `Some(None)` when that frame wants none.
    pub(crate) fn take_backdrop(&mut self) -> Option<Option<OverlayBackdrop>> {
        self.backdrop.take()
    }
    pub(crate) fn layer(&self) -> &objc2_quartz_core::CAMetalLayer {
        self.compositor.layer()
    }
    pub(crate) fn resize(&mut self, window: &Window) -> Result<(), Box<dyn Error>> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        self.compositor
            .resize_layer(polymer_renderer::Extent::new(size.width, size.height));
        Ok(())
    }
    pub(crate) fn draw(&mut self, window: &Window) -> Result<bool, Box<dyn Error>> {
        if self.pending.is_none() {
            self.pending = self.state.prepare(window);
            if let Some(frame) = &mut self.pending {
                let scale = frame.output.pixels_per_point;
                let mut backdrop = frame.backdrop.take();
                for pane in backdrop.iter_mut().flat_map(|backdrop| &mut backdrop.panes) {
                    pane.rect = pane.rect * scale;
                    pane.radius *= scale;
                }
                self.backdrop = Some(backdrop);
            }
        }
        let Some(frame) = &self.pending else {
            return Ok(false);
        };

        self.painter.prepare(&self.compositor, &frame.output)?;
        let painter = &mut self.painter;
        let presented = self
            .compositor
            .present_with(&CompositingPlan::new([0.; 4], vec![]), |pass| {
                painter.paint(pass, &frame.output, &frame.primitives)
            })?;
        if presented {
            self.pending = None;
        } else {
            self.state.request_immediate_repaint();
        }
        Ok(presented)
    }
}
