mod image;

use crate::native::Native;
use image::Image;
use polymer_os_windows::InlineDetour;
use std::ffi::CStr;
use windows_sys::Win32::System::{
    LibraryLoader::{GetModuleHandleW, GetProcAddress},
    Memory::{PAGE_READWRITE, VirtualProtect},
};

pub(crate) struct Platform;

impl Platform {
    pub(crate) fn module(name: Option<&str>) -> usize {
        let name = name.map(|name| name.encode_utf16().chain([0]).collect::<Vec<_>>());
        let name = name.as_ref().map_or(std::ptr::null(), |name| name.as_ptr());
        unsafe { GetModuleHandleW(name) as usize }
    }

    pub(crate) fn symbol(module: usize, name: &CStr) -> usize {
        let address = unsafe { GetProcAddress(module as _, name.as_ptr().cast()) };
        address.map_or(0, |address| address as usize)
    }

    pub(crate) fn vtables(module: usize, type_name: &str) -> Vec<(u32, usize)> {
        let image = unsafe { Image::at(module) };
        let found = image.vtables(type_name);
        if found.is_empty() {
            image.itanium().vtables(type_name)
        } else {
            found
        }
    }

    pub(crate) unsafe fn patch(slot: *mut usize, value: usize) -> Option<usize> {
        let mut previous = 0;
        if unsafe { VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut previous) } == 0 {
            return None;
        }
        let original = unsafe { slot.replace(value) };
        unsafe { VirtualProtect(slot.cast(), 8, previous, &mut previous) };
        Some(original)
    }
}

pub(crate) struct Detour(InlineDetour<Native>);

impl Detour {
    pub(crate) fn new(target: usize, replacement: Native) -> Self {
        let target = unsafe { std::mem::transmute::<usize, Native>(target) };
        Self(InlineDetour::new(target, replacement))
    }

    pub(crate) fn enable(&self) -> bool {
        self.0.enable().is_ok()
    }

    pub(crate) fn trampoline(&self) -> usize {
        self.0.trampoline() as usize
    }
}
