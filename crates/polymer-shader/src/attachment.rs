use dashmap::DashMap;
use librashader::presets::ShaderPresetPack;
use parking_lot::Mutex;
use peniko::ImageData;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use crate::ShaderModule;

static MODULES: LazyLock<DashMap<u32, Arc<ShaderModule>>> = LazyLock::new(DashMap::new);
static NEXT_MODULE: AtomicU32 = AtomicU32::new(1);
static IMAGES: LazyLock<DashMap<u64, Arc<ShaderAttachment>>> = LazyLock::new(DashMap::new);

impl ShaderModule {
    pub fn register(self) -> u32 {
        let id = NEXT_MODULE.fetch_add(1, Ordering::Relaxed) & 0x3fff_ffff;
        MODULES.insert(id, Arc::new(self));
        id
    }

    pub fn registered(id: u32) -> Option<Arc<Self>> {
        MODULES.get(&id).map(|module| module.clone())
    }

    pub fn unregister(id: u32) {
        MODULES.remove(&id);
    }
}

#[derive(Debug, Clone)]
pub struct VertexData {
    pub values: Vec<f32>,
    pub components: u32,
}

pub enum ShaderProgram {
    Glsl(Arc<ShaderModule>),
    Preset(ShaderPresetPack),
}

#[derive(Debug, Clone, Default)]
pub struct ShaderInputs {
    pub uniforms: HashMap<String, Vec<f32>>,
    pub attributes: HashMap<String, VertexData>,
    pub parameters: HashMap<String, f32>,
    pub passes: Option<usize>,
    pub samplers: HashMap<String, u64>,
}

/// A program attached to an element, and the inputs its script last set.
pub struct ShaderAttachment {
    pub program: ShaderProgram,
    inputs: Mutex<ShaderInputs>,
    revision: AtomicU64,
}

impl ShaderAttachment {
    pub fn new(program: ShaderProgram) -> Arc<Self> {
        Arc::new(Self {
            program,
            inputs: Mutex::default(),
            revision: AtomicU64::new(1),
        })
    }

    pub fn update(&self, change: impl FnOnce(&mut ShaderInputs)) {
        change(&mut self.inputs.lock());
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn inputs(&self) -> ShaderInputs {
        self.inputs.lock().clone()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
}

/// The attachment an element's widget paints through, shared with the document
/// that attaches and detaches programs.
#[derive(Clone, Default)]
pub struct ShaderSlot(Arc<Mutex<Option<Arc<ShaderAttachment>>>>);

impl ShaderSlot {
    pub fn set(&self, attachment: Option<Arc<ShaderAttachment>>) {
        *self.0.lock() = attachment;
    }

    pub fn get(&self) -> Option<Arc<ShaderAttachment>> {
        self.0.lock().clone()
    }

    pub fn attachment(image: &ImageData) -> Option<Arc<ShaderAttachment>> {
        IMAGES
            .get(&image.data.id())
            .map(|attachment| attachment.clone())
    }
}

/// The placeholder an element last painted through its shader slot, so the
/// rasterizer draws that image with the element's attached shader.
pub struct ShaderBinding {
    slot: ShaderSlot,
    bound: Option<ImageData>,
}

impl ShaderBinding {
    pub const fn new(slot: ShaderSlot) -> Self {
        Self { slot, bound: None }
    }

    pub fn is_attached(&self) -> bool {
        self.slot.get().is_some()
    }

    pub fn bind(&mut self, image: Option<&ImageData>) {
        let id = image.map(|image| image.data.id());
        if let Some(bound) = self.bound.take_if(|bound| Some(bound.data.id()) != id) {
            IMAGES.remove(&bound.data.id());
        }
        let Some(image) = image else {
            return;
        };
        match self.slot.get() {
            Some(attachment) => drop(IMAGES.insert(image.data.id(), attachment)),
            None => drop(IMAGES.remove(&image.data.id())),
        }
        self.bound = Some(image.clone());
    }
}

impl Drop for ShaderBinding {
    fn drop(&mut self) {
        self.bind(None);
    }
}
