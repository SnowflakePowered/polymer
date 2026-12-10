use super::gpu::{MsaaTarget, texture_2d};
use crate::wii::WiiBanner;
use bannerbobomb_parser::brlyt::{
    Material, Pane, PaneKind, Picture, TevStage, TextBox, TextureSrt, Window,
};
use bannerbobomb_parser::timeline::{MaterialState, PaneState};
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const TEXTURE_SLOTS: usize = 8;
const MAX_STAGES: usize = 16;
/// Uniform stride per draw; a multiple of every backend's offset alignment.
const MATERIAL_STRIDE: u64 = 2048;
const FRAMES_PER_SECOND: f32 = 60.0;
/// GX texture coordinate generator matrices start at `GX_TEXMTX0` in steps of three.
const TEXTURE_MATRIX_BASE: u8 = 30;
/// GX texture coordinate generator sources start at `GX_TG_TEX0`.
const TEXTURE_COORDINATE_BASE: u8 = 4;
const NO_TEXTURE: u32 = 0xFF;
/// GX_COLOR0A0, the rasterized vertex color channel.
const RASTER_COLOR: u8 = 4;

mod gpu;
mod layout;
mod tev;

pub(super) use gpu::{WiiRenderer, WiiTarget};
use layout::*;
use tev::*;
