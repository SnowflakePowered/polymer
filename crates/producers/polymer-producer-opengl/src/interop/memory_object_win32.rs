//! `GL_EXT_memory_object_win32` D3D12 external-memory interop.

use super::{
    GL_RGBA8, GL_TEXTURE_2D, GL_TEXTURE_BINDING_2D, GlBindFramebuffer, GlBlitFramebuffer,
    GlDeleteFramebuffers, GlFramebufferTexture2D, GlGenFramebuffers, Glenum, Glint, Glsizei,
    Gluint, glBindTexture, glDeleteTextures, glGenTextures, glGetIntegerv, proc,
};
use polymer_presentation::{
    Extent2D,
    producer::d3d12::{SharedD3d12Error, SharedD3d12Image},
};
use std::ffi::c_void;
use windows::Win32::Graphics::{
    Direct3D12::{
        D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
        ID3D12Device,
    },
    Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
};

type Gluint64 = u64;

pub(crate) const GL_DEVICE_LUID_EXT: Glenum = 0x9599;
const GL_DEDICATED_MEMORY_OBJECT_EXT: Glenum = 0x9581;
const GL_HANDLE_TYPE_D3D12_RESOURCE_EXT: Glenum = 0x958A;
pub(crate) const GL_HANDLE_TYPE_D3D12_FENCE_EXT: Glenum = 0x9594;
pub(crate) const GL_D3D12_FENCE_VALUE_EXT: Glenum = 0x9595;
pub(crate) const GL_LAYOUT_GENERAL_EXT: Glenum = 0x958D;

type GlGetUnsignedBytev = unsafe extern "system" fn(Glenum, *mut u8);
type GlCreateMemoryObjects = unsafe extern "system" fn(Glsizei, *mut Gluint);
type GlDeleteMemoryObjects = unsafe extern "system" fn(Glsizei, *const Gluint);
type GlMemoryObjectParameteriv = unsafe extern "system" fn(Gluint, Glenum, *const Glint);
type GlImportMemoryWin32Handle = unsafe extern "system" fn(Gluint, Gluint64, Glenum, *mut c_void);
type GlTexStorageMem2D =
    unsafe extern "system" fn(Glenum, Glsizei, Glenum, Glsizei, Glsizei, Gluint, Gluint64);
type GlGenSemaphores = unsafe extern "system" fn(Glsizei, *mut Gluint);
type GlDeleteSemaphores = unsafe extern "system" fn(Glsizei, *const Gluint);
type GlImportSemaphoreWin32Handle = unsafe extern "system" fn(Gluint, Glenum, *mut c_void);
type GlSemaphoreParameterui64v = unsafe extern "system" fn(Gluint, Glenum, *const Gluint64);
type GlSignalSemaphore =
    unsafe extern "system" fn(Gluint, Gluint, *const Gluint, Gluint, *const Gluint, *const Glenum);

#[derive(Clone, Copy)]
pub(crate) struct GlFunctions {
    pub(crate) get_unsigned_byte: GlGetUnsignedBytev,
    pub(crate) gen_framebuffers: GlGenFramebuffers,
    pub(crate) delete_framebuffers: GlDeleteFramebuffers,
    pub(crate) bind_framebuffer: GlBindFramebuffer,
    pub(crate) check_framebuffer: unsafe extern "system" fn(Glenum) -> Glenum,
    pub(crate) framebuffer_texture_2d: GlFramebufferTexture2D,
    pub(crate) blit_framebuffer: GlBlitFramebuffer,
    create_memory_objects: GlCreateMemoryObjects,
    pub(crate) delete_memory_objects: GlDeleteMemoryObjects,
    memory_object_parameter: GlMemoryObjectParameteriv,
    import_memory: GlImportMemoryWin32Handle,
    tex_storage_mem_2d: GlTexStorageMem2D,
    pub(crate) gen_semaphores: GlGenSemaphores,
    pub(crate) delete_semaphores: GlDeleteSemaphores,
    pub(crate) import_semaphore: GlImportSemaphoreWin32Handle,
    pub(crate) semaphore_parameter: GlSemaphoreParameterui64v,
    pub(crate) signal_semaphore: GlSignalSemaphore,
    pub(crate) wait_semaphore: GlSignalSemaphore,
}

impl GlFunctions {
    pub(crate) unsafe fn load() -> Option<Self> {
        if !unsafe { Self::extensions_supported() } {
            return None;
        }
        Some(Self {
            get_unsigned_byte: unsafe { proc(b"glGetUnsignedBytevEXT\0")? },
            gen_framebuffers: unsafe { proc(b"glGenFramebuffers\0")? },
            delete_framebuffers: unsafe { proc(b"glDeleteFramebuffers\0")? },
            bind_framebuffer: unsafe { proc(b"glBindFramebuffer\0")? },
            check_framebuffer: unsafe { proc(b"glCheckFramebufferStatus\0")? },
            framebuffer_texture_2d: unsafe { proc(b"glFramebufferTexture2D\0")? },
            blit_framebuffer: unsafe { proc(b"glBlitFramebuffer\0")? },
            create_memory_objects: unsafe { proc(b"glCreateMemoryObjectsEXT\0")? },
            delete_memory_objects: unsafe { proc(b"glDeleteMemoryObjectsEXT\0")? },
            memory_object_parameter: unsafe { proc(b"glMemoryObjectParameterivEXT\0")? },
            import_memory: unsafe { proc(b"glImportMemoryWin32HandleEXT\0")? },
            tex_storage_mem_2d: unsafe { proc(b"glTexStorageMem2DEXT\0")? },
            gen_semaphores: unsafe { proc(b"glGenSemaphoresEXT\0")? },
            delete_semaphores: unsafe { proc(b"glDeleteSemaphoresEXT\0")? },
            import_semaphore: unsafe { proc(b"glImportSemaphoreWin32HandleEXT\0")? },
            semaphore_parameter: unsafe { proc(b"glSemaphoreParameterui64vEXT\0")? },
            signal_semaphore: unsafe { proc(b"glSignalSemaphoreEXT\0")? },
            wait_semaphore: unsafe { proc(b"glWaitSemaphoreEXT\0")? },
        })
    }

    unsafe fn extensions_supported() -> bool {
        const GL_EXTENSIONS: Glenum = 0x1F03;
        const GL_NUM_EXTENSIONS: Glenum = 0x821D;
        type GetStringi = unsafe extern "system" fn(Glenum, Gluint) -> *const u8;
        let Some(get_string) = (unsafe { proc::<GetStringi>(b"glGetStringi\0") }) else {
            return false;
        };
        let mut count = 0;
        unsafe { glGetIntegerv(GL_NUM_EXTENSIONS, &mut count) };
        let mut supported = [false; 4];
        let required = [
            c"GL_EXT_memory_object",
            c"GL_EXT_memory_object_win32",
            c"GL_EXT_semaphore",
            c"GL_EXT_semaphore_win32",
        ];
        for index in 0..count.max(0) as u32 {
            let name = unsafe { get_string(GL_EXTENSIONS, index) };
            if name.is_null() {
                continue;
            }
            let name = unsafe { std::ffi::CStr::from_ptr(name.cast()) };
            for (supported, required) in supported.iter_mut().zip(required) {
                *supported |= name == required;
            }
        }
        supported.into_iter().all(|value| value)
    }
}

pub(crate) struct ExternalImage {
    pub(crate) shared: SharedD3d12Image,
    memory: Gluint,
    pub(crate) texture: Gluint,
    functions: GlFunctions,
}

unsafe impl Send for ExternalImage {}

impl ExternalImage {
    pub(crate) unsafe fn new(
        device: &ID3D12Device,
        functions: &GlFunctions,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let shared = SharedD3d12Image::new(
            device,
            Extent2D { width, height },
            DXGI_FORMAT_R8G8B8A8_UNORM,
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
        )
        .map_err(|error| match error {
            SharedD3d12Error::Create(error) => {
                format!("ID3D12Device::CreateCommittedResource: {error}")
            }
            SharedD3d12Error::Missing => "CreateCommittedResource returned no resource".into(),
            SharedD3d12Error::Share(error) => format!("CreateSharedHandle(resource): {error}"),
        })?;
        let mut memory = 0;
        let mut texture = 0;
        let dedicated = 1;
        let mut old_texture = 0;
        unsafe {
            (functions.create_memory_objects)(1, &mut memory);
            (functions.memory_object_parameter)(memory, GL_DEDICATED_MEMORY_OBJECT_EXT, &dedicated);
            (functions.import_memory)(
                memory,
                0,
                GL_HANDLE_TYPE_D3D12_RESOURCE_EXT,
                shared.raw_handle() as *mut c_void,
            );
            glGetIntegerv(GL_TEXTURE_BINDING_2D, &mut old_texture);
            glGenTextures(1, &mut texture);
            glBindTexture(GL_TEXTURE_2D, texture);
            (functions.tex_storage_mem_2d)(
                GL_TEXTURE_2D,
                1,
                GL_RGBA8,
                width as i32,
                height as i32,
                memory,
                0,
            );
            glBindTexture(GL_TEXTURE_2D, old_texture as u32);
        }
        Ok(Self {
            shared,
            memory,
            texture,
            functions: *functions,
        })
    }
}

impl Drop for ExternalImage {
    fn drop(&mut self) {
        unsafe {
            glDeleteTextures(1, &self.texture);
            (self.functions.delete_memory_objects)(1, &self.memory);
        }
    }
}
