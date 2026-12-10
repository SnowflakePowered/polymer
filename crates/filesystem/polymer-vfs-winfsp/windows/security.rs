use std::ffi::c_void;
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            GetSecurityDescriptorLength, PSECURITY_DESCRIPTOR,
        },
    },
    core::PCWSTR,
};

pub(super) struct SecurityDescriptor(Vec<u8>);

impl SecurityDescriptor {
    pub(super) fn full_access() -> winfsp::Result<Self> {
        let sddl: Vec<u16> = "O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;WD)"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let mut size = 0;
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                Some(&mut size),
            )?;
        }
        let length = unsafe { GetSecurityDescriptorLength(descriptor) } as usize;
        let bytes =
            unsafe { std::slice::from_raw_parts(descriptor.0.cast::<u8>(), length) }.to_vec();
        unsafe {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        Ok(Self(bytes))
    }

    pub(super) fn copy_to(&self, output: Option<&mut [c_void]>) -> u64 {
        if let Some(output) = output
            && output.len() >= self.0.len()
        {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.0.as_ptr(),
                    output.as_mut_ptr().cast::<u8>(),
                    self.0.len(),
                );
            }
        }
        self.0.len() as u64
    }
}
