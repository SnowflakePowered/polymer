mod detour;
mod image;
mod pages;

pub(crate) use detour::Detour;
use dispatch2::DispatchQueue;
use image::Image;
use pages::Pages;
use std::{
    ffi::{CStr, OsStr},
    os::unix::ffi::OsStrExt,
    path::Path,
};

unsafe extern "C" {
    fn _NSGetMachExecuteHeader() -> *const mach2::loader::mach_header;
}

pub(crate) struct Platform;

impl Platform {
    pub(crate) fn module(name: Option<&str>) -> usize {
        let Some(name) = name else {
            return unsafe { _NSGetMachExecuteHeader() } as usize;
        };
        (0..unsafe { mach2::dyld::_dyld_image_count() })
            .find(|&index| {
                let path = unsafe { mach2::dyld::_dyld_get_image_name(index) };
                !path.is_null()
                    && Path::new(OsStr::from_bytes(
                        unsafe { CStr::from_ptr(path) }.to_bytes(),
                    ))
                    .file_name()
                    .is_some_and(|file| file == name)
            })
            .map_or(
                0,
                |index| unsafe { mach2::dyld::_dyld_get_image_header(index) } as usize,
            )
    }

    pub(crate) fn symbol(module: usize, name: &CStr) -> usize {
        let mut info = unsafe { std::mem::zeroed::<libc::Dl_info>() };
        if module == 0 || unsafe { libc::dladdr(module as *const _, &mut info) } == 0 {
            return 0;
        }
        let handle = unsafe { libc::dlopen(info.dli_fname, libc::RTLD_NOLOAD | libc::RTLD_LAZY) };
        if handle.is_null() {
            return 0;
        }
        let address = unsafe { libc::dlsym(handle, name.as_ptr()) } as usize;
        unsafe { libc::dlclose(handle) };
        address
    }

    pub(crate) fn vtables(module: usize, type_name: &str) -> Vec<(u32, usize)> {
        unsafe { Image::at(module) }.vtables(type_name)
    }

    pub(crate) unsafe fn patch(slot: *mut usize, value: usize) -> Option<usize> {
        let original = unsafe { slot.read() };
        unsafe { Pages::write(slot as usize, &value.to_ne_bytes()) }.then_some(original)
    }

    pub(crate) fn main(task: impl FnOnce() + Send + 'static) {
        DispatchQueue::main().exec_async(task);
    }
}
