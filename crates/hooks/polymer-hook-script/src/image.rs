use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
use zerocopy::{FromBytes, Immutable, KnownLayout};

const NAME_OFFSET: usize = 16;

#[derive(FromBytes, Immutable, KnownLayout)]
#[repr(C)]
struct Locator {
    signature: u32,
    offset: u32,
    constructor: u32,
    descriptor: u32,
    hierarchy: u32,
    own: u32,
}

pub(crate) struct Image {
    base: usize,
    bytes: &'static [u8],
}

impl Image {
    pub(crate) unsafe fn at(base: usize) -> Self {
        let headers = unsafe { *((base + 0x3c) as *const u32) } as usize;
        let size = unsafe { *((base + headers + 0x50) as *const u32) } as usize;
        Self {
            base,
            bytes: unsafe { std::slice::from_raw_parts(base as *const u8, size) },
        }
    }

    pub(crate) fn vtables(&self, type_name: &str) -> Vec<(u32, usize)> {
        let name = [type_name.as_bytes(), &[0]].concat();
        let Some(descriptor) = self
            .bytes
            .windows(name.len())
            .position(|window| window == name)
            .and_then(|position| position.checked_sub(NAME_OFFSET))
            .and_then(|descriptor| u32::try_from(descriptor).ok())
        else {
            return Vec::new();
        };
        (0..self.bytes.len().saturating_sub(size_of::<Locator>()))
            .step_by(4)
            .filter_map(|offset| {
                let (locator, _) = Locator::read_from_prefix(&self.bytes[offset..]).ok()?;
                if locator.signature != 1
                    || locator.descriptor != descriptor
                    || locator.own as usize != offset
                {
                    return None;
                }
                let address = (self.base + offset).to_ne_bytes();
                let slot = self.bytes.chunks_exact(8).position(|chunk| chunk == address)?;
                Some((locator.offset, self.base + (slot + 1) * 8))
            })
            .collect()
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
