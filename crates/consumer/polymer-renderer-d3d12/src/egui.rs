//! Egui rendering commands appended to a Polymer D3D12 frame.
#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    error::Error,
    mem::{ManuallyDrop, size_of},
    ptr,
};

use crate::{
    D3d12Compositor, D3d12RenderPass,
    d3d12::{
        UploadArena, as_bytes, compile, create_root_signature, create_srv, create_texture,
        create_upload_buffer, gpu_handle, transition,
    },
};
use egui::{ClippedPrimitive, TextureId, epaint::Primitive};
use polymer_renderer::egui::{EguiImage, EguiPainter};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D12::*, Dxgi::Common::*},
    },
    core::{PCSTR, Result as WindowsResult},
};

const DESCRIPTOR_COUNT: u32 = 1_024;

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [u8; 4],
}

struct Texture {
    resource: ID3D12Resource,
    image: EguiImage,
    descriptor: u32,
}

struct FrameResources {
    uploads: UploadArena,
    garbage: Vec<ID3D12Resource>,
    descriptors: Vec<u32>,
}

impl FrameResources {
    const fn new() -> Self {
        Self {
            uploads: UploadArena::new(),
            garbage: Vec::new(),
            descriptors: Vec::new(),
        }
    }
}

/// D3D12 egui resources owned by a viewer rather than the game compositor.
pub struct D3d12EguiPainter {
    device: ID3D12Device,
    root_signature: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    srv_heap: ID3D12DescriptorHeap,
    srv_stride: u32,
    textures: HashMap<TextureId, Texture>,
    free_descriptors: Vec<u32>,
    frames: Vec<FrameResources>,
}

impl D3d12EguiPainter {
    pub fn new(
        device: ID3D12Device,
        target_format: DXGI_FORMAT,
        frames_in_flight: usize,
    ) -> Result<Self, Box<dyn Error>> {
        // SAFETY: every created D3D object is retained by the painter.
        unsafe {
            let root_signature = create_root_signature(&device)?;
            let pipeline = create_pipeline(&device, &root_signature, target_format)?;
            let srv_heap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: DESCRIPTOR_COUNT,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                ..Default::default()
            })?;
            let srv_stride =
                device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            Ok(Self {
                device,
                root_signature,
                pipeline,
                srv_heap,
                srv_stride,
                textures: HashMap::new(),
                free_descriptors: (0..DESCRIPTOR_COUNT).rev().collect(),
                frames: (0..frames_in_flight)
                    .map(|_| FrameResources::new())
                    .collect(),
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_indexed(
        &mut self,
        frame_index: usize,
        command_list: &ID3D12GraphicsCommandList,
        extent: (u32, u32),
        descriptor: u32,
        vertices: &[Vertex],
        indices: &[u32],
        scissor: RECT,
    ) -> Result<(), Box<dyn Error>> {
        let frame = &mut self.frames[frame_index];
        let vbv = D3D12_VERTEX_BUFFER_VIEW {
            BufferLocation: frame.uploads.write(
                &self.device,
                as_bytes(vertices),
                &mut frame.garbage,
            )?,
            SizeInBytes: size_of_val(vertices) as u32,
            StrideInBytes: size_of::<Vertex>() as u32,
        };
        let ibv = D3D12_INDEX_BUFFER_VIEW {
            BufferLocation: frame.uploads.write(
                &self.device,
                as_bytes(indices),
                &mut frame.garbage,
            )?,
            SizeInBytes: size_of_val(indices) as u32,
            Format: DXGI_FORMAT_R32_UINT,
        };
        // SAFETY: views point into this frame slot's retained upload arena.
        unsafe {
            command_list.RSSetViewports(&[D3D12_VIEWPORT {
                Width: extent.0 as f32,
                Height: extent.1 as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            command_list.RSSetScissorRects(&[scissor]);
            command_list.SetGraphicsRootDescriptorTable(
                0,
                gpu_handle(&self.srv_heap, self.srv_stride, descriptor),
            );
            command_list.IASetVertexBuffers(0, Some(&[vbv]));
            command_list.IASetIndexBuffer(Some(&ibv));
            command_list.DrawIndexedInstanced(indices.len() as u32, 1, 0, 0, 0);
        }
        Ok(())
    }

    fn upload_texture_deltas(
        &mut self,
        frame_index: usize,
        command_list: &ID3D12GraphicsCommandList,
        deltas: &[(TextureId, egui::epaint::ImageDelta)],
    ) -> Result<(), Box<dyn Error>> {
        for (id, delta) in deltas {
            let image =
                EguiImage::apply(self.textures.get(id).map(|texture| &texture.image), delta);
            let descriptor = self
                .free_descriptors
                .pop()
                .ok_or("D3D12 egui descriptor heap exhausted")?;
            // SAFETY: the copy is recorded into the open frame command list,
            // and returned resources are retained until this slot completes.
            let (resource, upload) =
                unsafe { upload_texture(&self.device, command_list, image.size, &image.pixels)? };
            // SAFETY: the descriptor is unused and the resource outlives it.
            unsafe {
                create_srv(
                    &self.device,
                    &self.srv_heap,
                    self.srv_stride,
                    descriptor,
                    &resource,
                )
            };
            if let Some(old) = self.textures.insert(
                *id,
                Texture {
                    resource,
                    image,
                    descriptor,
                },
            ) {
                self.frames[frame_index].descriptors.push(old.descriptor);
                self.frames[frame_index].garbage.push(old.resource);
            }
            self.frames[frame_index].garbage.push(upload);
        }
        Ok(())
    }
}

fn shader() -> &'static [u8] {
    br#"
struct VIn { float2 pos : POSITION; float2 uv : TEXCOORD0; float4 color : COLOR0; };
struct VOut { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; float4 color : COLOR0; };
VOut vs_main(VIn v) {
    VOut o; o.pos=float4(v.pos,0,1); o.uv=v.uv; o.color=v.color; return o;
}
Texture2D tex : register(t0); SamplerState samp : register(s0);
float4 ps_main(VOut i) : SV_TARGET { return tex.Sample(samp, i.uv) * i.color; }
"#
}

unsafe fn create_pipeline(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    target_format: DXGI_FORMAT,
) -> WindowsResult<ID3D12PipelineState> {
    let vertex = unsafe { compile(shader(), b"vs_main\0", b"vs_5_0\0")? };
    let pixel = unsafe { compile(shader(), b"ps_main\0", b"ps_5_0\0")? };
    let input = [
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: PCSTR(c"POSITION".as_ptr().cast()),
            Format: DXGI_FORMAT_R32G32_FLOAT,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            ..Default::default()
        },
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: PCSTR(c"TEXCOORD".as_ptr().cast()),
            Format: DXGI_FORMAT_R32G32_FLOAT,
            AlignedByteOffset: 8,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            ..Default::default()
        },
        D3D12_INPUT_ELEMENT_DESC {
            SemanticName: PCSTR(c"COLOR".as_ptr().cast()),
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            AlignedByteOffset: 16,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            ..Default::default()
        },
    ];
    let mut description = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: ManuallyDrop::new(Some(root.clone())),
        VS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: unsafe { vertex.GetBufferPointer() },
            BytecodeLength: unsafe { vertex.GetBufferSize() },
        },
        PS: D3D12_SHADER_BYTECODE {
            pShaderBytecode: unsafe { pixel.GetBufferPointer() },
            BytecodeLength: unsafe { pixel.GetBufferSize() },
        },
        BlendState: D3D12_BLEND_DESC {
            RenderTarget: [D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            }; 8],
            ..Default::default()
        },
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        },
        DepthStencilState: D3D12_DEPTH_STENCIL_DESC::default(),
        InputLayout: D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: input.as_ptr(),
            NumElements: input.len() as u32,
        },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    };
    description.RTVFormats[0] = target_format;
    // SAFETY: all pointer-backed members remain alive for the call.
    let result = unsafe { device.CreateGraphicsPipelineState(&description) };
    // SAFETY: release the manually-held COM pointer once the call is complete.
    unsafe {
        ManuallyDrop::drop(&mut description.pRootSignature);
    }
    result
}

unsafe fn upload_texture(
    device: &ID3D12Device,
    command_list: &ID3D12GraphicsCommandList,
    size: [usize; 2],
    pixels: &[u8],
) -> WindowsResult<(ID3D12Resource, ID3D12Resource)> {
    let texture = unsafe {
        create_texture(
            device,
            size[0] as u32,
            size[1] as u32,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?
    };
    let pitch = (size[0] * 4).div_ceil(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize)
        * D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize;
    let upload = unsafe { create_upload_buffer(device, (pitch * size[1]) as u64)? };
    let mut mapped = ptr::null_mut();
    unsafe {
        upload.Map(0, None, Some(&mut mapped))?;
        for row in 0..size[1] {
            ptr::copy_nonoverlapping(
                pixels.as_ptr().add(row * size[0] * 4),
                mapped.cast::<u8>().add(row * pitch),
                size[0] * 4,
            );
        }
        upload.Unmap(0, None);
    }
    let mut destination = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(texture.clone())),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: 0,
        },
    };
    let mut source = D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(Some(upload.clone())),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    Width: size[0] as u32,
                    Height: size[1] as u32,
                    Depth: 1,
                    RowPitch: pitch as u32,
                },
            },
        },
    };
    unsafe {
        command_list.CopyTextureRegion(&destination, 0, 0, 0, &source, None);
        transition(
            command_list,
            &texture,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        );
        ManuallyDrop::drop(&mut destination.pResource);
        ManuallyDrop::drop(&mut source.pResource);
    }
    Ok((texture, upload))
}

impl EguiPainter for D3d12EguiPainter {
    type Compositor = D3d12Compositor;
    type RenderPass<'frame> = D3d12RenderPass<'frame>;

    fn paint(
        &mut self,
        pass: &mut D3d12RenderPass<'_>,
        output: &egui::FullOutput,
        primitives: &[ClippedPrimitive],
    ) -> Result<(), Box<dyn Error>> {
        let frame_index = pass.frame_index();
        {
            let frame = self
                .frames
                .get_mut(frame_index)
                .ok_or("D3D12 egui frame index is outside the painter's flight slots")?;
            frame.garbage.clear();
            frame.uploads.reset();
            self.free_descriptors.append(&mut frame.descriptors);
        }

        self.upload_texture_deltas(frame_index, pass.command_list(), &output.textures_delta.set)?;

        let command_list = pass.command_list();
        // SAFETY: the compositor's command list is open with a render target
        // bound for the lifetime of the pass.
        unsafe {
            command_list.SetPipelineState(&self.pipeline);
            command_list.SetGraphicsRootSignature(&self.root_signature);
            command_list.SetDescriptorHeaps(&[Some(self.srv_heap.clone())]);
            command_list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        }

        let extent = pass.extent();
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let Some(descriptor) = self
                .textures
                .get(&mesh.texture_id)
                .map(|texture| texture.descriptor)
            else {
                continue;
            };
            let vertices = mesh
                .vertices
                .iter()
                .map(|vertex| Vertex {
                    position: [
                        vertex.pos.x * output.pixels_per_point / extent.0 as f32 * 2.0 - 1.0,
                        1.0 - vertex.pos.y * output.pixels_per_point / extent.1 as f32 * 2.0,
                    ],
                    uv: [vertex.uv.x, vertex.uv.y],
                    color: vertex.color.to_array(),
                })
                .collect::<Vec<_>>();
            let clip = primitive.clip_rect;
            let scissor = RECT {
                left: (clip.min.x * output.pixels_per_point).floor().max(0.0) as i32,
                top: (clip.min.y * output.pixels_per_point).floor().max(0.0) as i32,
                right: (clip.max.x * output.pixels_per_point)
                    .ceil()
                    .min(extent.0 as f32) as i32,
                bottom: (clip.max.y * output.pixels_per_point)
                    .ceil()
                    .min(extent.1 as f32) as i32,
            };
            self.draw_indexed(
                frame_index,
                command_list,
                extent,
                descriptor,
                &vertices,
                &mesh.indices,
                scissor,
            )?;
        }

        for texture_id in &output.textures_delta.free {
            if let Some(texture) = self.textures.remove(texture_id) {
                let frame = &mut self.frames[frame_index];
                frame.descriptors.push(texture.descriptor);
                frame.garbage.push(texture.resource);
            }
        }
        Ok(())
    }
}
