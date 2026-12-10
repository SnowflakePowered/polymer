use super::{InputPriority, InputRouter};
use polymer_input::{PlayerIndex, PointerFlags, PointerReport};
use polymer_protocol::input::PointerPhase;
use polymer_renderer::{input::PointerEventSink, layout::Rect};
use std::time::Instant;

impl InputRouter {
    #[allow(clippy::too_many_arguments)]
    pub fn route_game_pointer(
        &mut self,
        phase: PointerPhase,
        button: u32,
        horizontal: i32,
        vertical: i32,
        presentation: &polymer_renderer::Presentation,
        plan: &polymer_renderer::CompositingPlan,
        pointer: &polymer_renderer::SurfacePointerSender,
    ) {
        let _ = self.pointer_routing.send(
            phase,
            button,
            horizontal,
            vertical,
            presentation,
            plan,
            pointer,
        );
    }

    pub fn route_device_pointers(
        &mut self,
        presentation: &polymer_renderer::Presentation,
        plan: &polymer_renderer::CompositingPlan,
        pointer: &polymer_renderer::SurfacePointerSender,
    ) {
        use polymer_controllers::topology::{PointerMode, PointerSource};

        let routes = self.topology.as_ref().map_or_else(Vec::new, |topology| {
            topology
                .ports
                .iter()
                .map(|port| (port.player, port.pointer))
                .collect()
        });
        let extent = presentation.viewer_extent();
        let bounds = Rect::new(0, 0, extent.width, extent.height);
        for (player, binding) in routes {
            let index = PlayerIndex::new(player);
            if self.priority != InputPriority::Game
                || binding.mode != PointerMode::AbsoluteScreen
                || matches!(
                    binding.source,
                    PointerSource::None | PointerSource::HostMouse
                )
            {
                self.hub.set_pointer_override(index, None);
                self.pointer_revisions[usize::from(player)] = None;
                continue;
            }
            let Some((revision, sample)) = self.hub.pointer_snapshot(index) else {
                self.hub.set_pointer_override(index, None);
                self.pointer_revisions[usize::from(player)] = None;
                continue;
            };
            let Some(projector) = self.pointer_projectors.get_mut(usize::from(player)) else {
                continue;
            };
            if self.pointer_revisions[usize::from(player)] != Some(revision) {
                projector.accept(&sample, bounds, Instant::now());
                self.pointer_revisions[usize::from(player)] = Some(revision);
            }
            let Some(projected) = projector.project(presentation, plan) else {
                self.hub.set_pointer_override(index, None);
                continue;
            };
            let _ = pointer.send_pointer(projected.connection, projected.pointer);
            let current = self
                .hub
                .state(index)
                .map(|state| state.pointer)
                .unwrap_or_default();
            let flags = PointerFlags::PROJECTED
                | PointerFlags::DEVICE
                | if current.flags.contains(PointerFlags::CONTACT) {
                    PointerFlags::CONTACT
                } else {
                    PointerFlags::default()
                };
            self.hub.set_pointer_override(
                index,
                Some(PointerReport {
                    position: projected.normalized,
                    delta: [0; 2],
                    flags,
                    kind: current.kind,
                }),
            );
        }
    }

    pub fn cancel_pointer_connection(
        &mut self,
        connection: u64,
        presentation: &polymer_renderer::Presentation,
        plan: &polymer_renderer::CompositingPlan,
        pointer: &polymer_renderer::SurfacePointerSender,
    ) {
        self.pointer_routing
            .cancel(connection, presentation, plan, pointer);
    }
}
