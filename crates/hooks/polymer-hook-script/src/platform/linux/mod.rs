mod image;
mod pages;

use image::Object;
pub(super) use pages::Pages;
use std::ffi::CStr;

pub(crate) struct Platform;

impl Platform {
    pub(crate) fn module(name: Option<&str>) -> usize {
        let objects = Object::loaded();
        let found = match name {
            None => objects.first(),
            Some(name) => objects
                .iter()
                .find(|object| object.path.file_name().is_some_and(|file| file == name)),
        };
        found.map_or(0, |object| object.base)
    }

    /// Android loads an emulator's libraries into its class loader's linker namespace, which only
    /// the handle its loader returned reaches. A library loaded before that, such as a system
    /// library, is read for the export itself.
    #[cfg(target_os = "android")]
    pub(crate) fn symbol(module: usize, name: &CStr) -> usize {
        let objects = Object::loaded();
        let Some(object) = objects.iter().find(|object| object.base == module) else {
            return 0;
        };
        let file = object.path.file_name().map(|file| file.to_string_lossy());
        file.and_then(|file| polymer_hook::android::ImportTable::exported(&file, name))
            .map_or_else(
                || object.exported(name),
                |address| address.as_ptr() as usize,
            )
    }

    #[cfg(not(target_os = "android"))]
    pub(crate) fn symbol(module: usize, name: &CStr) -> usize {
        let mut info = unsafe { std::mem::zeroed::<libc::Dl_info>() };
        if module == 0 || unsafe { libc::dladdr(module as *const _, &mut info) } == 0 {
            return 0;
        }
        let path = match module == Self::module(None) {
            true => std::ptr::null(),
            false => info.dli_fname,
        };
        let handle = unsafe { libc::dlopen(path, libc::RTLD_NOLOAD | libc::RTLD_LAZY) };
        if handle.is_null() {
            return 0;
        }
        let address = unsafe { libc::dlsym(handle, name.as_ptr()) } as usize;
        unsafe { libc::dlclose(handle) };
        address
    }

    pub(crate) fn vtables(module: usize, type_name: &str) -> Vec<(u32, usize)> {
        Object::loaded()
            .into_iter()
            .find(|object| object.base == module)
            .map_or_else(Vec::new, |object| object.image().vtables(type_name))
    }

    pub(crate) unsafe fn patch(slot: *mut usize, value: usize) -> Option<usize> {
        let original = unsafe { slot.read() };
        unsafe { Pages::write(slot as usize, &value.to_ne_bytes()) }.then_some(original)
    }
}
