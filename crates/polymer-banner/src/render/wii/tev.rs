use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Stage {
    color: [u32; 4],
    alpha: [u32; 4],
    config: [u32; 4],
    indirect: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MaterialUniform {
    registers: [[f32; 4]; 4],
    constants: [[f32; 4]; 4],
    swap_tables: [[u32; 4]; 4],
    info: [u32; 4],
    indirect_orders: [u32; 4],
    indirect_matrices: [[f32; 4]; 6],
    stages: [Stage; MAX_STAGES],
}

impl Stage {
    /// Operation, bias, scale, clamp, output register, and constant selection
    /// packed as the shader reads them.
    fn operation(
        operation: u8,
        bias: u8,
        scale: u8,
        clamp: bool,
        register: u8,
        constant: u8,
    ) -> u32 {
        u32::from(operation & 0xF)
            | u32::from(bias & 3) << 4
            | u32::from(scale & 3) << 6
            | u32::from(clamp) << 8
            | u32::from(register & 3) << 9
            | u32::from(constant & 0x1F) << 11
    }

    fn new(stage: &TevStage) -> Self {
        Self {
            color: stage.color_inputs.map(u32::from),
            alpha: stage.alpha_inputs.map(u32::from),
            config: [
                u32::from(stage.texture_coordinate)
                    | u32::from(stage.raster_color) << 8
                    | u32::from(stage.raster_swap) << 16
                    | u32::from(stage.texture_swap) << 24,
                if stage.texture_map == 0xFF {
                    NO_TEXTURE
                } else {
                    u32::from(stage.texture_map)
                },
                Self::operation(
                    stage.color_operation,
                    stage.color_bias,
                    stage.color_scale,
                    stage.color_clamp,
                    stage.color_register,
                    stage.color_constant,
                ),
                Self::operation(
                    stage.alpha_operation,
                    stage.alpha_bias,
                    stage.alpha_scale,
                    stage.alpha_clamp,
                    stage.alpha_register,
                    stage.alpha_constant,
                ),
            ],
            indirect: [
                u32::from(stage.indirect_texture & 3)
                    | u32::from(stage.indirect_format & 3) << 4
                    | u32::from(stage.indirect_bias & 7) << 8
                    | u32::from(stage.indirect_matrix & 0xF) << 12
                    | u32::from(stage.indirect_wrap_s & 0xF) << 16
                    | u32::from(stage.indirect_wrap_t & 0xF) << 20
                    | u32::from(stage.indirect_add_previous) << 24,
                0,
                0,
                0,
            ],
        }
    }

    /// NW4R's default combiner for materials without TEV stages: blend between
    /// the black and white registers by the texture, then modulate by the
    /// rasterized color.
    fn defaults(textured: bool) -> Vec<Self> {
        const ZERO_COLOR: u32 = 15;
        const ZERO_ALPHA: u32 = 7;
        let pass = Self::operation(0, 0, 0, true, 0, 0);
        let modulate = Self {
            color: [ZERO_COLOR, 0, 10, ZERO_COLOR],
            alpha: [ZERO_ALPHA, 0, 5, ZERO_ALPHA],
            config: [u32::from(RASTER_COLOR) << 8, NO_TEXTURE, pass, pass],
            indirect: [0; 4],
        };
        if !textured {
            return vec![Self {
                color: [ZERO_COLOR, ZERO_COLOR, ZERO_COLOR, 10],
                alpha: [ZERO_ALPHA, ZERO_ALPHA, ZERO_ALPHA, 5],
                ..modulate
            }];
        }
        vec![
            Self {
                color: [2, 4, 8, ZERO_COLOR],
                alpha: [1, 2, 4, ZERO_ALPHA],
                config: [0xFF << 8, 0, pass, pass],
                indirect: [0; 4],
            },
            modulate,
        ]
    }
}

impl MaterialUniform {
    /// `textured` selects the default combiner for a bound texture when the
    /// material has no stages, as text panes bind their font sheet.
    pub(super) fn new(material: &Material, state: &MaterialState, textured: bool) -> Self {
        let register = |color: [f32; 4]| color.map(|value| value / 255.0);
        let stages = if material.tev_stages.is_empty() {
            Stage::defaults(textured || !material.texture_references.is_empty())
        } else {
            material
                .tev_stages
                .iter()
                .take(MAX_STAGES)
                .map(Stage::new)
                .collect()
        };
        let mut uniform = Self::zeroed();
        uniform.registers = [
            [0.0; 4],
            register(state.foreground_color),
            register(state.background_color),
            register(state.color_register_3),
        ];
        uniform.constants = state.constant_colors.map(register);
        uniform.swap_tables = material.tev_swap_table.map_or([[0, 1, 2, 3]; 4], |table| {
            table.tables.map(|row| row.map(u32::from))
        });
        uniform.info[0] = stages.len() as u32;
        if let Some(compare) = material.alpha_compare {
            uniform.info[1] = u32::from(compare.comparison_0)
                | u32::from(compare.comparison_1) << 8
                | u32::from(compare.operation) << 16;
            uniform.info[2] = u32::from(compare.reference_0) | u32::from(compare.reference_1) << 8;
            uniform.info[3] = 1;
        }
        for (index, order) in material.indirect_texture_orders.iter().take(4).enumerate() {
            uniform.indirect_orders[index] = u32::from(order.texture_coordinate)
                | u32::from(order.texture_map) << 8
                | u32::from(order.scale_s) << 16
                | u32::from(order.scale_t) << 24;
        }
        for (index, srt) in state.indirect_texture_srts.iter().take(3).enumerate() {
            let (sin, cos) = srt.rotation.to_radians().sin_cos();
            uniform.indirect_matrices[index * 2] = [
                srt.scale[0] * cos,
                -srt.scale[1] * sin,
                srt.translation[0],
                0.0,
            ];
            uniform.indirect_matrices[index * 2 + 1] = [
                srt.scale[0] * sin,
                srt.scale[1] * cos,
                srt.translation[1],
                0.0,
            ];
        }
        uniform.stages[..stages.len()].copy_from_slice(&stages);
        uniform
    }
}

/// GX blend configuration, which selects a render pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Blend {
    blend_type: u8,
    source: u8,
    destination: u8,
}

impl Blend {
    /// GX_BM_BLEND with source alpha, the NW4R default.
    const DEFAULT: Self = Self {
        blend_type: 1,
        source: 4,
        destination: 5,
    };

    pub(super) fn new(material: &Material) -> Self {
        material.blend_mode.map_or(Self::DEFAULT, |blend| Self {
            blend_type: blend.blend_type,
            source: blend.source_factor,
            destination: blend.destination_factor,
        })
    }

    /// GX factors, where "color" means the other side's color.
    fn factor(value: u8, source: bool) -> wgpu::BlendFactor {
        use wgpu::BlendFactor::*;
        match (value, source) {
            (0, _) => Zero,
            (1, _) => One,
            (2, true) => Dst,
            (2, false) => Src,
            (3, true) => OneMinusDst,
            (3, false) => OneMinusSrc,
            (4, _) => SrcAlpha,
            (5, _) => OneMinusSrcAlpha,
            (6, _) => DstAlpha,
            _ => OneMinusDstAlpha,
        }
    }

    /// Output is straight alpha drawn into a premultiplied target, so alpha
    /// always accumulates as "over".
    pub(super) fn state(self) -> wgpu::BlendState {
        let alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let color = match self.blend_type {
            0 => wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            3 => wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::ReverseSubtract,
            },
            1 => wgpu::BlendComponent {
                src_factor: Self::factor(self.source, true),
                dst_factor: Self::factor(self.destination, false),
                operation: wgpu::BlendOperation::Add,
            },
            _ => Self::DEFAULT.state().color,
        };
        wgpu::BlendState { color, alpha }
    }
}
