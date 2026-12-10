use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Matrix = [[f32; 4]; 4];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ModelVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
}

/// RGBA8 pixels with their full mip chain, largest level first.
pub struct ModelImage {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

impl ModelImage {
    pub const MAX_DIMENSION: u32 = 2048;
    pub const LABEL_DIMENSION: u32 = 1024;

    pub fn decode(bytes: &[u8], limit: u32) -> Option<Self> {
        let mut image = image::load_from_memory(bytes).ok()?;
        if image.width().max(image.height()) > limit {
            image = image.resize(limit, limit, image::imageops::FilterType::Triangle);
        }
        let mut level = image.into_rgba8();
        let (width, height) = level.dimensions();
        let mut levels = Vec::new();
        loop {
            let (w, h) = level.dimensions();
            let next = (w > 1 || h > 1).then(|| {
                image::imageops::resize(
                    &level,
                    (w / 2).max(1),
                    (h / 2).max(1),
                    image::imageops::FilterType::Triangle,
                )
            });
            levels.push(level.into_raw());
            match next {
                Some(smaller) => level = smaller,
                None => break,
            }
        }
        Some(Self {
            width,
            height,
            levels,
        })
    }
}

/// How a material's base color alpha covers what lies behind it.
#[derive(Clone, Copy, PartialEq)]
pub enum ModelAlpha {
    Opaque,
    Mask(f32),
    Blend,
}

pub struct ModelMaterial {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub double_sided: bool,
    pub alpha: ModelAlpha,
    pub base_color_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub occlusion_texture: Option<usize>,
}

pub struct ModelPrimitive {
    pub vertices: Vec<ModelVertex>,
    pub indices: Vec<u32>,
    pub material: Option<usize>,
}

/// A glTF binary flattened into world-space primitives.
pub struct ModelScene {
    pub primitives: Vec<ModelPrimitive>,
    pub materials: Vec<ModelMaterial>,
    pub images: Vec<Option<ModelImage>>,
    pub center: [f32; 3],
    pub radius: f32,
}

impl ModelScene {
    const IDENTITY: Matrix = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];

    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let gltf = gltf::Gltf::from_slice(bytes).ok()?;
        let blob = gltf.blob.as_deref();
        let view_bytes = |view: gltf::buffer::View| {
            let start = view.offset();
            blob.filter(|_| matches!(view.buffer().source(), gltf::buffer::Source::Bin))
                .and_then(|blob| blob.get(start..start + view.length()))
        };
        let images = gltf
            .images()
            .map(|image| match image.source() {
                gltf::image::Source::View { view, .. } => view_bytes(view)
                    .and_then(|bytes| ModelImage::decode(bytes, ModelImage::MAX_DIMENSION)),
                gltf::image::Source::Uri { .. } => None,
            })
            .collect();
        let texture = |info: Option<gltf::texture::Texture>| info.map(|t| t.source().index());
        let materials = gltf
            .materials()
            .map(|material| {
                let pbr = material.pbr_metallic_roughness();
                ModelMaterial {
                    name: material.name().unwrap_or_default().to_owned(),
                    base_color: pbr.base_color_factor(),
                    metallic: pbr.metallic_factor(),
                    roughness: pbr.roughness_factor(),
                    normal_scale: material.normal_texture().map_or(1.0, |n| n.scale()),
                    occlusion_strength: material.occlusion_texture().map_or(1.0, |o| o.strength()),
                    double_sided: material.double_sided(),
                    alpha: match material.alpha_mode() {
                        gltf::material::AlphaMode::Opaque => ModelAlpha::Opaque,
                        gltf::material::AlphaMode::Mask => {
                            ModelAlpha::Mask(material.alpha_cutoff().unwrap_or(0.5))
                        }
                        gltf::material::AlphaMode::Blend => ModelAlpha::Blend,
                    },
                    base_color_texture: texture(pbr.base_color_texture().map(|t| t.texture())),
                    metallic_roughness_texture: texture(
                        pbr.metallic_roughness_texture().map(|t| t.texture()),
                    ),
                    normal_texture: texture(material.normal_texture().map(|t| t.texture())),
                    occlusion_texture: texture(material.occlusion_texture().map(|t| t.texture())),
                }
            })
            .collect();
        let mut primitives = Vec::new();
        let scene = gltf.default_scene().or_else(|| gltf.scenes().next())?;
        let mut pending = scene
            .nodes()
            .map(|node| (node, Self::IDENTITY))
            .collect::<Vec<_>>();
        while let Some((node, parent)) = pending.pop() {
            let world = Self::multiply(&parent, &node.transform().matrix());
            pending.extend(node.children().map(|child| (child, world)));
            let Some(mesh) = node.mesh() else {
                continue;
            };
            for primitive in mesh.primitives() {
                let reader = primitive.reader(|buffer| match buffer.source() {
                    gltf::buffer::Source::Bin => blob,
                    gltf::buffer::Source::Uri(_) => None,
                });
                let Some(positions) = reader.read_positions() else {
                    continue;
                };
                let mut normals = reader.read_normals();
                let mut tangents = reader.read_tangents();
                let mut uvs = reader.read_tex_coords(0).map(|uvs| uvs.into_f32());
                let vertices = positions
                    .map(|position| {
                        let normal = normals.as_mut().and_then(Iterator::next);
                        let tangent = tangents.as_mut().and_then(Iterator::next);
                        let t = tangent.unwrap_or([1.0, 0.0, 0.0, 1.0]);
                        ModelVertex {
                            position: Self::transform(&world, position, 1.0),
                            normal: Self::normalize(Self::transform(
                                &world,
                                normal.unwrap_or([0.0, 1.0, 0.0]),
                                0.0,
                            )),
                            tangent: {
                                let [x, y, z] = Self::normalize(Self::transform(
                                    &world,
                                    [t[0], t[1], t[2]],
                                    0.0,
                                ));
                                [x, y, z, t[3]]
                            },
                            uv: uvs.as_mut().and_then(Iterator::next).unwrap_or_default(),
                        }
                    })
                    .collect::<Vec<_>>();
                let indices = reader.read_indices().map_or_else(
                    || (0..vertices.len() as u32).collect(),
                    |indices| indices.into_u32().collect(),
                );
                primitives.push(ModelPrimitive {
                    vertices,
                    indices,
                    material: primitive.material().index(),
                });
            }
        }
        let (min, max) = primitives
            .iter()
            .flat_map(|primitive| &primitive.vertices)
            .fold(([f32::MAX; 3], [f32::MIN; 3]), |(min, max), vertex| {
                (
                    std::array::from_fn(|axis| min[axis].min(vertex.position[axis])),
                    std::array::from_fn(|axis| max[axis].max(vertex.position[axis])),
                )
            });
        let center = std::array::from_fn(|axis| (min[axis] + max[axis]) * 0.5);
        let radius = (0..3)
            .map(|axis| (max[axis] - min[axis]) * 0.5)
            .map(|extent| extent * extent)
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        Some(Self {
            primitives,
            materials,
            images,
            center,
            radius,
        })
    }

    fn multiply(left: &Matrix, right: &Matrix) -> Matrix {
        std::array::from_fn(|column| {
            std::array::from_fn(|row| (0..4).map(|k| left[k][row] * right[column][k]).sum())
        })
    }

    fn transform(matrix: &Matrix, value: [f32; 3], w: f32) -> [f32; 3] {
        std::array::from_fn(|row| {
            matrix[0][row] * value[0]
                + matrix[1][row] * value[1]
                + matrix[2][row] * value[2]
                + matrix[3][row] * w
        })
    }

    fn normalize(value: [f32; 3]) -> [f32; 3] {
        let length = value
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        value.map(|component| component / length)
    }
}

/// Where a `<model-viewer>` camera sits and how the model turns, following
/// model-viewer's `camera-orbit`, `field-of-view` and `orientation`: azimuth
/// and polar angle in radians, distance as a fraction of the distance that
/// frames the model, and the model's roll, pitch and yaw about its center.
#[derive(Clone, Copy)]
pub struct ModelCamera {
    pub theta: f32,
    pub phi: f32,
    pub distance: f32,
    pub fov: f32,
    pub spin: f32,
    pub orientation: [f32; 3],
}

impl Default for ModelCamera {
    fn default() -> Self {
        Self {
            theta: 0.0,
            phi: 75f32.to_radians(),
            distance: 1.05,
            fov: 30f32.to_radians(),
            spin: 0.0,
            orientation: [0.0; 3],
        }
    }
}

/// An image that replaces the base color of the materials named `material`.
#[derive(Default)]
pub struct ModelLabel {
    pub material: String,
    pub source: Option<String>,
    pub disc: bool,
    pub image: Option<Arc<ModelImage>>,
    pub revision: u64,
}

/// The state a `<model-viewer>` element shares with the rasterizer, which
/// draws it again only while it spins or after `revision` changes. Elements
/// showing the same `src` share one scene.
#[derive(Default)]
pub struct ModelView {
    pub scene: Arc<OnceLock<ModelScene>>,
    pub camera: Mutex<ModelCamera>,
    pub label: Arc<Mutex<ModelLabel>>,
    pub revision: AtomicU64,
}

impl ModelView {
    pub fn touch(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }
}
