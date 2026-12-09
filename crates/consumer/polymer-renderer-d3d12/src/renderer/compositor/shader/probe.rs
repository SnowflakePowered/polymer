use super::*;
use polymer_renderer::renderer::shader::ShaderProbe;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::System::Threading::CreateEventW;

/// Runs a filter chain over a black input, with or without a white inset
/// rectangle, to find where the chain draws its input.
struct Probe<'a> {
    device: &'a ID3D12Device,
    queue: &'a ID3D12CommandQueue,
    chain: &'a mut FilterChain,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    fence_value: u64,
    event: HANDLE,
    rtv_heap: ID3D12DescriptorHeap,
    rtv_stride: u32,
    input: (ID3D12Resource, (u32, u32)),
    output: (ID3D12Resource, (u32, u32)),
}

impl ShaderStage {
    /// Measures whether a preset places the image inside its viewport itself,
    /// from how widely it responds to a 4:3 input inside a 16:9 viewport.
    pub fn probe_viewport(pack: ShaderPresetPack) -> Result<ShaderViewport, String> {
        unsafe {
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device)
                .map_err(|error| error.to_string())?;
            let device = device.ok_or("D3D12 did not create a device")?;
            let mut chain =
                FilterChain::load_from_pack(pack, &device, Some(&FilterChainOptions::default()))
                    .map_err(|error| error.to_string())?;
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .map_err(|error| error.to_string())?;
            let bounds = Probe::new(
                &device,
                &queue,
                &mut chain,
                ShaderProbe::INPUT,
                ShaderProbe::OUTPUT,
            )
            .and_then(|mut probe| probe.bounds())
            .map_err(|error| error.to_string())?;
            Ok(ShaderProbe::viewport(bounds))
        }
    }
}

impl D3d12Compositor {
    /// Where an `element` preset draws the composed surfaces, in swapchain pixels.
    pub fn measure_shader_content(&mut self) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let Some(mut stage) = self.shader.take() else {
            return Ok(None);
        };
        let measured = self.measure_through(&mut stage);
        self.shader = Some(stage);
        measured
    }

    fn measure_through(
        &mut self,
        stage: &mut ShaderStage,
    ) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let (Some(canvas), Some(output), ShaderViewport::Element) = (
            stage.canvas.as_ref().map(|target| target.extent),
            stage.output.as_ref().map(|target| target.extent),
            stage.viewport,
        ) else {
            return Ok(None);
        };
        self.wait_idle()?;
        let (device, queue) = (
            self.consumer.device().clone(),
            self.consumer.queue().clone(),
        );
        let bounds =
            unsafe { Probe::new(&device, &queue, &mut stage.chain, canvas, output)?.bounds()? };
        stage.clock.clear_history();
        Ok(ShaderProbe::content(bounds, output))
    }
}

impl<'a> Probe<'a> {
    unsafe fn new(
        device: &'a ID3D12Device,
        queue: &'a ID3D12CommandQueue,
        chain: &'a mut FilterChain,
        input: (u32, u32),
        output: (u32, u32),
    ) -> Result<Self, Box<dyn Error>> {
        unsafe {
            let allocator: ID3D12CommandAllocator =
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
            list.Close()?;
            let rtv_heap: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 2,
                    ..Default::default()
                })?;
            let rtv_stride =
                device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
            let input_texture =
                ShaderTarget::create(device, input, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE)?;
            let output_texture =
                ShaderTarget::create(device, output, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
            device.CreateRenderTargetView(
                &input_texture,
                None,
                cpu_handle(&rtv_heap, rtv_stride, 0),
            );
            device.CreateRenderTargetView(
                &output_texture,
                None,
                cpu_handle(&rtv_heap, rtv_stride, 1),
            );
            Ok(Self {
                fence: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                fence_value: 0,
                event: CreateEventW(None, false, false, None)?,
                device,
                queue,
                chain,
                allocator,
                list,
                rtv_heap,
                rtv_stride,
                input: (input_texture, input),
                output: (output_texture, output),
            })
        }
    }

    /// The normalized output bounds that respond at full strength to the
    /// inset rectangle, or `None` when the output ignores its input.
    unsafe fn bounds(&mut self) -> Result<Option<[f32; 4]>, Box<dyn Error>> {
        let dark = unsafe { self.render(false)? };
        let lit = unsafe { self.render(true)? };
        Ok(ShaderProbe::bounds(&dark, &lit, self.output.1))
    }

    /// Renders the chain over the probe input and reads the final frame back
    /// as tightly packed BGRA.
    unsafe fn render(&mut self, lit: bool) -> Result<Vec<u8>, Box<dyn Error>> {
        let input_rtv = cpu_handle(&self.rtv_heap, self.rtv_stride, 0);
        let output_rtv = cpu_handle(&self.rtv_heap, self.rtv_stride, 1);
        let (input, output) = (self.input.1, self.output.1);
        let size = Size::new(output.0, output.1);
        let [left, top, right, bottom] = ShaderProbe::inset(input);
        let inset = RECT {
            left: left as i32,
            top: top as i32,
            right: right as i32,
            bottom: bottom as i32,
        };
        let readback = unsafe { Readback::new(self.device, &self.output.0)? };
        for frame in 0..ShaderProbe::FRAMES {
            unsafe {
                self.allocator.Reset()?;
                self.list.Reset(&self.allocator, None)?;
                if frame == 0 {
                    transition(
                        &self.list,
                        &self.input.0,
                        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    );
                    self.list
                        .ClearRenderTargetView(input_rtv, &[0.0, 0.0, 0.0, 1.0], None);
                    if lit {
                        self.list.ClearRenderTargetView(
                            input_rtv,
                            &[1.0, 1.0, 1.0, 1.0],
                            Some(&[inset]),
                        );
                    }
                    transition(
                        &self.list,
                        &self.input.0,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    );
                }
                self.chain.frame(
                    &self.list,
                    D3D12InputImage::from(self.input.0.to_ref()),
                    &Viewport {
                        x: 0.0,
                        y: 0.0,
                        mvp: None,
                        output: D3D12OutputView::new_from_raw(output_rtv, size, SWAPCHAIN_FORMAT),
                        size,
                    },
                    ShaderProbe::FIRST_FRAME + frame,
                    Some(&FrameOptions {
                        clear_history: frame == 0,
                        ..Default::default()
                    }),
                )?;
                if frame + 1 == ShaderProbe::FRAMES {
                    readback.record(
                        &self.list,
                        &self.output.0,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                    );
                }
                self.list.Close()?;
                self.queue
                    .ExecuteCommandLists(&[Some(self.list.cast::<ID3D12CommandList>()?)]);
                self.fence_value += 1;
                self.queue.Signal(&self.fence, self.fence_value)?;
                self.fence
                    .SetEventOnCompletion(self.fence_value, self.event)?;
                WaitForSingleObject(self.event, INFINITE);
            }
        }
        Ok(unsafe { readback.read()? })
    }
}

impl Drop for Probe<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}
