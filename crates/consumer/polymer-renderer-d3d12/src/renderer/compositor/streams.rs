use super::*;

impl D3d12Compositor {
    pub fn import_stream(
        &mut self,
        connection: u64,
        stream: &StreamReady,
        shared: &polymer_ipc::Win32Resources,
        quarter_turns: u8,
    ) -> Result<(), Box<dyn Error>> {
        let identity = SurfaceIdentity {
            surface_id: stream.surface_id.0,
            target_window: stream.source_window,
            flip_y: stream.bottom_up,
        };
        let imported = self.consumer.import(stream, shared)?;
        self.attach_stream(connection, imported, identity, quarter_turns)
    }

    pub fn import_local_stream(
        &mut self,
        connection: u64,
        imported: ImportedD3d12Stream,
    ) -> Result<(), Box<dyn Error>> {
        let identity = SurfaceIdentity {
            surface_id: connection,
            target_window: 0,
            flip_y: false,
        };
        self.attach_stream(connection, imported, identity, 0)
    }

    fn attach_stream(
        &mut self,
        connection: u64,
        imported: ImportedD3d12Stream,
        identity: SurfaceIdentity,
        quarter_turns: u8,
    ) -> Result<(), Box<dyn Error>> {
        if !self.mode.accepts(connection) {
            return Err(
                format!("connection {connection} does not belong to {:?}", self.mode).into(),
            );
        }
        self.disconnect_stream(connection)?;
        if FIRST_CONTENT_DESCRIPTOR + (self.surfaces.len() as u32 + 1) * SURFACE_DESCRIPTORS
            > SHADER_OUTPUT_DESCRIPTOR
        {
            return Err("D3D12 surface descriptor heap is full".into());
        }
        self.surfaces.push(ImportedSurface::new(
            self.consumer.device(),
            imported,
            identity,
            connection,
            quarter_turns,
        )?);
        self.surfaces
            .sort_by_key(|surface| polymer_renderer::surface_sort_key(surface.surface_id));
        self.refresh_surface_descriptors()?;
        Ok(())
    }

    pub(super) fn release_imported_streams(&mut self) -> windows::core::Result<()> {
        for surface in &self.surfaces {
            surface
                .imported
                .signal_release(self.consumer.queue(), RELEASE_ALL_SYNC_VALUE)?;
        }
        self.wait_idle()?;
        self.surfaces.clear();
        Ok(())
    }

    pub(super) fn refresh_surface_descriptors(&mut self) -> windows::core::Result<()> {
        // Sorting or removing a surface moves descriptor ranges. Retire every
        // draw using the old ranges before writing any descriptors.
        self.wait_idle()?;
        for (index, surface) in self.surfaces.iter_mut().enumerate() {
            surface.descriptor = FIRST_CONTENT_DESCRIPTOR + index as u32 * SURFACE_DESCRIPTORS;
            surface.write_descriptors(self.consumer.device(), &self.srv_heap, self.srv_stride);
        }
        Ok(())
    }
}

impl Renderer for D3d12Compositor {
    fn import_surface_offer(
        &mut self,
        offer: &SurfaceOffer,
        quarter_turns: u8,
    ) -> Result<(), Box<dyn Error>> {
        let shared = offer
            .win32_resources()
            .ok_or("stream resources were revoked")?;
        self.import_stream(
            offer.connection_id(),
            offer.stream(),
            &shared,
            quarter_turns,
        )
    }

    fn set_latest(&mut self, connection: u64, frame: FrameReady) {
        let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.connection == connection)
        else {
            return;
        };
        if surface.imported.resource(frame.slot).is_none() {
            return;
        }
        surface.frames.offer(frame);
    }

    fn received_surfaces(&self) -> Vec<ReceivedSurface> {
        self.surfaces
            .iter()
            .filter_map(|surface| {
                let frame = surface.frames.frame()?;
                let image_extent = polymer_renderer::renderer::image_extent(
                    surface.imported.width,
                    surface.imported.height,
                    surface.quarter_turns,
                );
                Some(ReceivedSurface {
                    connection: surface.connection,
                    surface_id: surface.surface_id,
                    target_window: surface.target_window,
                    image_extent,
                    quarter_turns: surface.quarter_turns,
                    flip_y: surface.flip_y,
                    frame,
                })
            })
            .collect()
    }

    fn has_pending_frame(&self) -> bool {
        self.surfaces
            .iter()
            .any(|surface| surface.frames.has_pending())
    }

    fn disconnect_stream(&mut self, connection: u64) -> Result<(), Box<dyn Error>> {
        if let Some(index) = self
            .surfaces
            .iter()
            .position(|surface| surface.connection == connection)
        {
            let surface = self.surfaces.remove(index);
            surface
                .imported
                .signal_release(self.consumer.queue(), RELEASE_ALL_SYNC_VALUE)?;
            self.wait_idle()?;
            self.refresh_surface_descriptors()?;
        }
        Ok(())
    }

    fn recreate_swapchain(&mut self, window: &impl RenderWindow) -> Result<bool, Box<dyn Error>> {
        self.resize(window)
    }

    fn begin_frame(&mut self) {
        D3d12Compositor::begin_frame(self);
    }

    fn present(&mut self, plan: &CompositingPlan) -> Result<bool, Box<dyn Error>> {
        self.present_with(plan, |_| Ok(()))
    }
}
