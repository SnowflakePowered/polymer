use std::ffi::c_char;

unsafe extern "C" {
    fn __clear_cache(start: *mut c_char, end: *mut c_char);
}

pub(crate) struct Pages;

impl Pages {
    pub(crate) unsafe fn write(address: usize, bytes: &[u8]) -> bool {
        let Some(protection) = Self::protection(address) else {
            return false;
        };
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let start = address & !(page - 1);
        let length = (address + bytes.len()).next_multiple_of(page) - start;
        let writable = protection | libc::PROT_WRITE;
        if unsafe { libc::mprotect(start as *mut _, length, writable) } != 0 {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len()) };
        unsafe { libc::mprotect(start as *mut _, length, protection) };
        if protection & libc::PROT_EXEC != 0 {
            unsafe { Self::flush(address, bytes.len()) };
        }
        true
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn executable(code: &[u32]) -> Option<usize> {
        let bytes = code
            .iter()
            .flat_map(|word| word.to_ne_bytes())
            .collect::<Vec<_>>();
        let memory = Self::allocate(None, bytes.len())?;
        unsafe { Self::seal(memory, &bytes) }.then_some(memory)
    }

    pub(crate) fn allocate(near: Option<usize>, length: usize) -> Option<usize> {
        let Some(near) = near else {
            return Self::map(0, length, 0);
        };
        let step = 1 << 20;
        let base = near & !(step - 1);
        (1..2048)
            .flat_map(|index| {
                [
                    base.checked_sub(index * step),
                    base.checked_add(index * step),
                ]
            })
            .flatten()
            .find_map(|hint| Self::map(hint, length, libc::MAP_FIXED_NOREPLACE))
    }

    fn map(hint: usize, length: usize, flags: i32) -> Option<usize> {
        let memory = unsafe {
            libc::mmap(
                hint as *mut _,
                length,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | flags,
                -1,
                0,
            )
        };
        if memory == libc::MAP_FAILED {
            return None;
        }
        if hint != 0 && memory as usize != hint {
            unsafe { libc::munmap(memory, length) };
            return None;
        }
        Some(memory as usize)
    }

    pub(crate) unsafe fn seal(memory: usize, code: &[u8]) -> bool {
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), memory as *mut u8, code.len()) };
        let executable = libc::PROT_READ | libc::PROT_EXEC;
        if unsafe { libc::mprotect(memory as *mut _, code.len(), executable) } != 0 {
            unsafe { libc::munmap(memory as *mut _, code.len()) };
            return false;
        }
        unsafe { Self::flush(memory, code.len()) };
        true
    }

    unsafe fn flush(address: usize, length: usize) {
        unsafe { __clear_cache(address as *mut c_char, (address + length) as *mut c_char) };
    }

    fn protection(address: usize) -> Option<i32> {
        let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
        maps.lines().find_map(|line| {
            let (range, rest) = line.split_once(' ')?;
            let (start, end) = range.split_once('-')?;
            let start = usize::from_str_radix(start, 16).ok()?;
            let end = usize::from_str_radix(end, 16).ok()?;
            let permissions = rest.as_bytes().get(..3)?;
            (start..end).contains(&address).then(|| {
                [libc::PROT_READ, libc::PROT_WRITE, libc::PROT_EXEC]
                    .into_iter()
                    .zip(permissions)
                    .filter(|(_, flag)| **flag != b'-')
                    .fold(libc::PROT_NONE, |protection, (bit, _)| protection | bit)
            })
        })
    }
}
