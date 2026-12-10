//! Typed hook chains with argument projection.
//!
//! An exported Vulkan command can carry more ABI arguments than an observer
//! needs. The chain owns continuation through every observer; handlers only
//! receive the arguments declared when they are registered.

macro_rules! resolve_proc {
    (command_buffer, $handle:expr, $name:expr, $ty:ty) => {{
        crate::layer::hook_state()
            .command_dispatch_data($handle)
            .and_then(|(gdpa, device)| unsafe {
                crate::terminal::device_proc::<$ty>(gdpa, device, $name)
            })
    }};
    (device, $handle:expr, $name:expr, $ty:ty) => {{
        crate::layer::hook_state()
            .device_gdpa($handle)
            .and_then(|gdpa| unsafe { crate::terminal::device_proc::<$ty>(gdpa, $handle, $name) })
    }};
    (instance, $handle:expr, $name:expr, $ty:ty) => {{
        crate::layer::hook_state()
            .instance_gipa($handle)
            .and_then(|gipa| unsafe { crate::terminal::instance_proc::<$ty>(gipa, $handle, $name) })
    }};
    (queue, $handle:expr, $name:expr, $ty:ty) => {{
        crate::layer::hook_state()
            .queue_dispatch_data($handle)
            .and_then(|(gdpa, device)| unsafe {
                crate::terminal::device_proc::<$ty>(gdpa, device, $name)
            })
    }};
    (physical_device, $handle:expr, $name:expr, $ty:ty) => {{
        crate::layer::hook_state()
            .physical_device_state($handle)
            .and_then(|state| unsafe {
                crate::terminal::instance_proc::<$ty>(state.next_gipa, state.instance, $name)
            })
    }};
    (command_buffer_device, $handle:expr, $($name:literal)|+, $ty:ty) => {{
        crate::layer::hook_state()
            .command_dispatch_data($handle)
            .and_then(|(gdpa, device)| unsafe {
                None::<$ty>
                    $(.or_else(|| crate::terminal::device_proc::<$ty>(gdpa, device, $name)))+
                    .map(|next| (next, device))
            })
    }};
}
pub(crate) use resolve_proc;

macro_rules! forward_vk_proc {
    ($kind:ident $handle:ident, $name:ident, else $fallback:ident; ($($arg:expr),*)) => {
        polymer_hook::__paste! {{
            const NAME: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(
                concat!(stringify!($name), "\0").as_bytes(),
            ) {
                Ok(name) => name,
                Err(_) => panic!("Vulkan command name"),
            };
            let Some(next): Option<ash::vk::[<PFN_ $name>]> =
                crate::hook_chain::resolve_proc!($kind, $handle, NAME, ash::vk::[<PFN_ $name>])
            else {
                return ash::vk::Result::$fallback;
            };
            unsafe { next($($arg),*) }
        }}
    };
}
pub(crate) use forward_vk_proc;

macro_rules! vulkan_terminal {
    (($($abi_arg:ident),*); dynamic proc $resolve_arg:ident, $name:literal: $next_module:ident::$next_ty:ident; fallback ();) => {
        || {
            let resolved: Option<$next_module::$next_ty> =
                crate::hook_chain::resolve_proc!($resolve_arg, $resolve_arg, $name, $next_module::$next_ty);
            if let Some(next) = resolved {
                unsafe { next($($abi_arg),*) };
            }
        }
    };
    (($($abi_arg:ident),*); dynamic proc $resolve_arg:ident, $name:literal: $next_module:ident::$next_ty:ident; fallback $fallback:expr;) => {
        || {
            let resolved: Option<$next_module::$next_ty> =
                crate::hook_chain::resolve_proc!($resolve_arg, $resolve_arg, $name, $next_module::$next_ty);
            resolved.map_or($fallback, |next| unsafe { next($($abi_arg),*) })
        }
    };
}
pub(crate) use vulkan_terminal;
