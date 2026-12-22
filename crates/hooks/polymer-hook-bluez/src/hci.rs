use crate::runtime::{Next, Runtime};
use rustix::event::{EventfdFlags, eventfd};
use std::{
    ffi::{c_char, c_int, c_ulong, c_void},
    os::fd::IntoRawFd,
};
use zerocopy::{
    FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned,
    byteorder::{LittleEndian, NativeEndian, U16},
};

#[repr(C)]
#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
struct InquiryRequest {
    device: U16<NativeEndian>,
    flags: U16<NativeEndian>,
    lap: [u8; 3],
    length: u8,
    responses: u8,
    padding: u8,
}

#[repr(C)]
#[derive(FromBytes, IntoBytes, KnownLayout, Immutable, Unaligned)]
struct InquiryInfo {
    address: [u8; 6],
    page_scan_repetition_mode: u8,
    page_scan_period_mode: u8,
    page_scan_mode: u8,
    class: [u8; 3],
    clock_offset: U16<LittleEndian>,
}

const _: () = assert!(size_of::<InquiryRequest>() == 10 && size_of::<InquiryInfo>() == 14);

type GetRoute = unsafe extern "C" fn(*mut c_void) -> c_int;
type OpenDevice = unsafe extern "C" fn(c_int) -> c_int;
type ReadRemoteName =
    unsafe extern "C" fn(c_int, *const [u8; 6], u8, u16, c_int, *mut c_char, c_int) -> c_int;
type Ioctl = unsafe extern "C" fn(c_int, c_ulong, ...) -> c_int;

struct Inquiry;

impl Inquiry {
    const REQUEST: c_ulong = 0x8004_48f0;
    const WIIMOTE_CLASS: [u8; 3] = [0x04, 0x25, 0x00];

    unsafe fn answer(runtime: &Runtime, argument: *mut c_void) -> c_int {
        let header = unsafe {
            std::slice::from_raw_parts_mut(argument.cast::<u8>(), size_of::<InquiryRequest>())
        };
        let Ok(request) = InquiryRequest::mut_from_bytes(header) else {
            return Runtime::fail(libc::EINVAL, -1);
        };
        let capacity = usize::from(request.responses);
        let wiimotes = runtime.wiimotes();
        let count = wiimotes.len().min(capacity);
        request.responses = count as u8;
        let entries = unsafe {
            std::slice::from_raw_parts_mut(
                argument.cast::<u8>().add(size_of::<InquiryRequest>()),
                count * size_of::<InquiryInfo>(),
            )
        };
        let Ok(entries) = <[InquiryInfo]>::mut_from_bytes(entries) else {
            return Runtime::fail(libc::EINVAL, -1);
        };
        for (entry, binding) in entries.iter_mut().zip(&wiimotes) {
            *entry = InquiryInfo {
                address: Runtime::address(binding),
                page_scan_repetition_mode: 1,
                page_scan_period_mode: 0,
                page_scan_mode: 0,
                class: Self::WIIMOTE_CLASS,
                clock_offset: U16::ZERO,
            };
        }
        tracing::debug!(count, "answered a BlueZ inquiry with Polymer Wii Remotes");
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hci_get_route(address: *mut c_void) -> c_int {
    static NEXT: Next<GetRoute> = Next::new();
    if Runtime::get().is_some() {
        return 0;
    }
    NEXT.get(c"hci_get_route")
        .map_or(-1, |next| unsafe { next(address) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hci_open_dev(device: c_int) -> c_int {
    static NEXT: Next<OpenDevice> = Next::new();
    if Runtime::get().is_some() {
        return eventfd(0, EventfdFlags::CLOEXEC).map_or_else(
            |errno| Runtime::fail(errno.raw_os_error(), -1),
            IntoRawFd::into_raw_fd,
        );
    }
    NEXT.get(c"hci_open_dev")
        .map_or(-1, |next| unsafe { next(device) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn hci_read_remote_name_with_clock_offset(
    socket: c_int,
    address: *const [u8; 6],
    page_scan_repetition_mode: u8,
    clock_offset: u16,
    length: c_int,
    name: *mut c_char,
    timeout: c_int,
) -> c_int {
    static NEXT: Next<ReadRemoteName> = Next::new();
    let Some(runtime) = Runtime::get() else {
        return NEXT
            .get(c"hci_read_remote_name_with_clock_offset")
            .map_or(-1, |next| unsafe {
                next(
                    socket,
                    address,
                    page_scan_repetition_mode,
                    clock_offset,
                    length,
                    name,
                    timeout,
                )
            });
    };
    let Some(binding) = runtime.wiimote(unsafe { &*address }) else {
        return Runtime::fail(libc::EHOSTDOWN, -1);
    };
    let label: &[u8] = if binding.product_id == 0x0330 {
        b"Nintendo RVL-CNT-01-TR"
    } else {
        b"Nintendo RVL-CNT-01"
    };
    let output = unsafe {
        std::slice::from_raw_parts_mut(name.cast::<u8>(), usize::try_from(length).unwrap_or(0))
    };
    let Some(terminator) = output.len().checked_sub(1) else {
        return Runtime::fail(libc::EINVAL, -1);
    };
    let copied = label.len().min(terminator);
    output[..copied].copy_from_slice(&label[..copied]);
    output[copied] = 0;
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ioctl(fd: c_int, request: c_ulong, argument: *mut c_void) -> c_int {
    static NEXT: Next<Ioctl> = Next::new();
    if request == Inquiry::REQUEST
        && let Some(runtime) = Runtime::get()
    {
        return unsafe { Inquiry::answer(runtime, argument) };
    }
    NEXT.get(c"ioctl")
        .map_or(-1, |next| unsafe { next(fd, request, argument) })
}
