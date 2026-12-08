use mach2::{
    kern_return::KERN_SUCCESS,
    traps::mach_task_self,
    vm::{mach_vm_protect, mach_vm_region},
    vm_prot::{VM_PROT_COPY, VM_PROT_EXECUTE, VM_PROT_READ, VM_PROT_WRITE},
    vm_region::{VM_REGION_BASIC_INFO_64, vm_region_basic_info_64},
};
use std::ffi::c_void;

unsafe extern "C" {
    fn sys_icache_invalidate(start: *mut c_void, length: usize);
}

pub(crate) struct Pages;

impl Pages {
    pub(crate) unsafe fn write(address: usize, bytes: &[u8]) -> bool {
        let task = unsafe { mach_task_self() };
        let mut region = address as u64;
        let mut size = 0;
        let mut info = unsafe { std::mem::zeroed::<vm_region_basic_info_64>() };
        let mut count = vm_region_basic_info_64::count();
        let mut object = 0;
        let found = unsafe {
            mach_vm_region(
                task,
                &mut region,
                &mut size,
                VM_REGION_BASIC_INFO_64,
                (&raw mut info).cast(),
                &mut count,
                &mut object,
            )
        };
        if found != KERN_SUCCESS {
            return false;
        }
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let start = address & !(page - 1);
        let length = ((address + bytes.len()).next_multiple_of(page) - start) as u64;
        let writable = VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY;
        if unsafe { mach_vm_protect(task, start as u64, length, 0, writable) } != KERN_SUCCESS {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len()) };
        unsafe { mach_vm_protect(task, start as u64, length, 0, info.protection) };
        if info.protection & VM_PROT_EXECUTE != 0 {
            unsafe { sys_icache_invalidate(address as *mut c_void, bytes.len()) };
        }
        true
    }

    pub(crate) fn executable(code: &[u32]) -> Option<usize> {
        let length = size_of_val(code);
        let memory = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT,
                -1,
                0,
            )
        };
        if memory == libc::MAP_FAILED {
            return None;
        }
        unsafe {
            libc::pthread_jit_write_protect_np(0);
            std::ptr::copy_nonoverlapping(code.as_ptr(), memory.cast(), code.len());
            libc::pthread_jit_write_protect_np(1);
            sys_icache_invalidate(memory, length);
        }
        Some(memory as usize)
    }
}
