//! OpenGL entry points resolved through GLX, and the EXT external-object
//! extensions that import Vulkan allocations and semaphores.

use std::ffi::{CStr, c_void};

pub(super) const GL_TEXTURE_2D: u32 = 0x0DE1;
pub(super) const GL_TEXTURE_BINDING_2D: u32 = 0x8069;
pub(super) const GL_RGBA8: u32 = 0x8058;
pub(super) const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
pub(super) const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
pub(super) const GL_READ_FRAMEBUFFER_BINDING: u32 = 0x8CAA;
pub(super) const GL_DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
pub(super) const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
pub(super) const GL_FRAMEBUFFER_COMPLETE: u32 = 0x8CD5;
pub(super) const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
pub(super) const GL_LINEAR: u32 = 0x2601;
pub(super) const GL_SCISSOR_TEST: u32 = 0x0C11;
pub(super) const GL_FRAMEBUFFER_SRGB: u32 = 0x8DB9;
pub(super) const GL_READ_BUFFER: u32 = 0x0C02;
pub(super) const GL_DOUBLEBUFFER: u32 = 0x0C32;
pub(super) const GL_BACK: u32 = 0x0405;
pub(super) const GL_FRONT: u32 = 0x0404;
pub(super) const GL_DEDICATED_MEMORY_OBJECT_EXT: u32 = 0x9581;
pub(super) const GL_HANDLE_TYPE_OPAQUE_FD_EXT: u32 = 0x9586;
pub(super) const GL_LAYOUT_GENERAL_EXT: u32 = 0x958D;
pub(super) const GL_TEXTURE_TILING_EXT: u32 = 0x9580;
pub(super) const GL_LINEAR_TILING_EXT: i32 = 0x9585;
const GL_DEVICE_UUID_EXT: u32 = 0x9597;
const GL_DRIVER_UUID_EXT: u32 = 0x9598;
const GL_EXTENSIONS: u32 = 0x1F03;
const GL_NUM_EXTENSIONS: u32 = 0x821D;

type GetProcAddress = unsafe extern "C" fn(*const u8) -> *const c_void;

macro_rules! gl_functions {
    ($($field:ident: fn($($argument:ty),*) $(-> $result:ty)? = $name:literal;)*) => {
        /// Entry points of the context that was current when they were loaded.
        #[derive(Clone, Copy)]
        pub(crate) struct Gl {
            $(pub(super) $field: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Gl {
            unsafe fn resolve(get: GetProcAddress) -> Option<Self> {
                Some(Self {
                    $($field: unsafe {
                        let address = get(concat!($name, "\0").as_ptr());
                        (!address.is_null()).then(|| std::mem::transmute_copy(&address))?
                    },)*
                })
            }
        }
    };
}

gl_functions! {
    get_integer: fn(u32, *mut i32) = "glGetIntegerv";
    is_enabled: fn(u32) -> u8 = "glIsEnabled";
    enable: fn(u32) = "glEnable";
    disable: fn(u32) = "glDisable";
    read_buffer: fn(u32) = "glReadBuffer";
    finish: fn() = "glFinish";
    flush: fn() = "glFlush";
    get_string: fn(u32, u32) -> *const u8 = "glGetStringi";
    gen_textures: fn(i32, *mut u32) = "glGenTextures";
    delete_textures: fn(i32, *const u32) = "glDeleteTextures";
    bind_texture: fn(u32, u32) = "glBindTexture";
    tex_parameter: fn(u32, u32, i32) = "glTexParameteri";
    gen_framebuffers: fn(i32, *mut u32) = "glGenFramebuffers";
    delete_framebuffers: fn(i32, *const u32) = "glDeleteFramebuffers";
    bind_framebuffer: fn(u32, u32) = "glBindFramebuffer";
    check_framebuffer: fn(u32) -> u32 = "glCheckFramebufferStatus";
    framebuffer_texture_2d: fn(u32, u32, u32, u32, i32) = "glFramebufferTexture2D";
    blit_framebuffer: fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32) = "glBlitFramebuffer";
    get_unsigned_byte: fn(u32, *mut u8) = "glGetUnsignedBytevEXT";
    get_unsigned_byte_indexed: fn(u32, u32, *mut u8) = "glGetUnsignedBytei_vEXT";
    create_memory_objects: fn(i32, *mut u32) = "glCreateMemoryObjectsEXT";
    delete_memory_objects: fn(i32, *const u32) = "glDeleteMemoryObjectsEXT";
    memory_object_parameter: fn(u32, u32, *const i32) = "glMemoryObjectParameterivEXT";
    import_memory: fn(u32, u64, u32, i32) = "glImportMemoryFdEXT";
    tex_storage_mem_2d: fn(u32, i32, u32, i32, i32, u32, u64) = "glTexStorageMem2DEXT";
    gen_semaphores: fn(i32, *mut u32) = "glGenSemaphoresEXT";
    delete_semaphores: fn(i32, *const u32) = "glDeleteSemaphoresEXT";
    import_semaphore: fn(u32, u32, i32) = "glImportSemaphoreFdEXT";
    signal_semaphore: fn(u32, u32, *const u32, u32, *const u32, *const u32) = "glSignalSemaphoreEXT";
    wait_semaphore: fn(u32, u32, *const u32, u32, *const u32, *const u32) = "glWaitSemaphoreEXT";
}

impl Gl {
    const REQUIRED: [&CStr; 4] = [
        c"GL_EXT_memory_object",
        c"GL_EXT_memory_object_fd",
        c"GL_EXT_semaphore",
        c"GL_EXT_semaphore_fd",
    ];

    /// # Safety
    /// A GL context must be current on this thread.
    pub(super) unsafe fn load() -> Result<Self, String> {
        let gl = [c"glXGetProcAddressARB", c"eglGetProcAddress"]
            .into_iter()
            .map(|name| unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) })
            .filter(|get| !get.is_null())
            .find_map(|get| unsafe {
                Self::resolve(std::mem::transmute::<*mut c_void, GetProcAddress>(get))
            })
            .ok_or("an OpenGL entry point is missing")?;
        let mut count = 0;
        unsafe { (gl.get_integer)(GL_NUM_EXTENSIONS, &mut count) };
        let names = (0..count.max(0) as u32)
            .map(|index| unsafe { (gl.get_string)(GL_EXTENSIONS, index) })
            .filter(|name| !name.is_null())
            .map(|name| unsafe { CStr::from_ptr(name.cast()) })
            .collect::<Vec<_>>();
        match Self::REQUIRED
            .into_iter()
            .find(|required| !names.contains(required))
        {
            Some(missing) => Err(format!("{} is unavailable", missing.to_string_lossy())),
            None => Ok(gl),
        }
    }

    /// The context's device and driver UUIDs.
    pub(super) fn uuids(&self) -> ([u8; 16], [u8; 16]) {
        let (mut device, mut driver) = ([0; 16], [0; 16]);
        unsafe {
            (self.get_unsigned_byte_indexed)(GL_DEVICE_UUID_EXT, 0, device.as_mut_ptr());
            (self.get_unsigned_byte)(GL_DRIVER_UUID_EXT, driver.as_mut_ptr());
        }
        (device, driver)
    }
}
