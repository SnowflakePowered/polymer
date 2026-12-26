use crate::{NativeWindow, ProcessId};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};

pub struct WindowKeyForwarder {
    viewer: HWND,
    context: *mut std::sync::atomic::AtomicIsize,
}

impl WindowKeyForwarder {
    pub fn install(
        viewer: NativeWindow,
        backing_window: std::sync::Arc<std::sync::atomic::AtomicIsize>,
    ) -> std::io::Result<Self> {
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let context =
            std::sync::Arc::into_raw(backing_window) as *mut std::sync::atomic::AtomicIsize;
        let viewer = viewer.hwnd();
        // SAFETY: context remains allocated until Drop removes this exact
        // subclass, and the viewer HWND is live while the forwarder is held.
        if unsafe {
            SetWindowSubclass(
                viewer,
                Some(key_forward_subclass),
                context as usize,
                context as usize,
            )
        } == false
        {
            // SAFETY: installation failed, so no callback owns this Arc.
            unsafe { drop(std::sync::Arc::from_raw(context)) };
            Err(std::io::Error::last_os_error())
        } else {
            Ok(Self { viewer, context })
        }
    }
}

impl Drop for WindowKeyForwarder {
    fn drop(&mut self) {
        use windows::Win32::UI::Shell::RemoveWindowSubclass;
        // SAFETY: this removes the callback before releasing its context.
        unsafe {
            let _ = RemoveWindowSubclass(
                self.viewer,
                Some(key_forward_subclass),
                self.context as usize,
            );
            drop(std::sync::Arc::from_raw(self.context));
        }
    }
}

unsafe extern "system" fn key_forward_subclass(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _subclass_id: usize,
    context: usize,
) -> windows::Win32::Foundation::LRESULT {
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::{
        Shell::DefSubclassProc,
        WindowsAndMessaging::{
            PostMessageW, SIZE_MINIMIZED, WM_CHAR, WM_DEADCHAR, WM_KEYDOWN, WM_KEYUP, WM_SIZE,
            WM_SYSCHAR, WM_SYSDEADCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_UNICHAR,
        },
    };
    // SAFETY: SetWindowSubclass supplies the live Arc allocation above.
    let target =
        unsafe { &*(context as *const std::sync::atomic::AtomicIsize) }.load(Ordering::Acquire);

    // Resizing the foreground viewer deactivates the hidden source window. Restore
    // its logical focus without showing it or changing its size.
    if message == WM_SIZE && wparam.0 != SIZE_MINIMIZED as usize && target != 0 {
        unsafe { NativeWindow(target).post_logical_focus() };
    }
    if matches!(
        message,
        WM_KEYDOWN
            | WM_KEYUP
            | WM_SYSKEYDOWN
            | WM_SYSKEYUP
            | WM_CHAR
            | WM_DEADCHAR
            | WM_SYSCHAR
            | WM_SYSDEADCHAR
            | WM_UNICHAR
    ) && target != 0
    {
        if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) {
            unsafe { NativeWindow(target).post_logical_focus() };
        }
        let _ = unsafe { PostMessageW(Some(HWND(target as *mut _)), message, wparam, lparam) };
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

pub struct ExtendedTitleBar;

impl ExtendedTitleBar {
    /// Extends the client area into the title bar. Without `buttons` the
    /// system caption buttons are neither drawn nor hit-tested.
    pub fn install(window: NativeWindow, buttons: bool) -> std::io::Result<()> {
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let window = window.hwnd();
        if unsafe { SetWindowSubclass(window, Some(Self::subclass), 0, buttons as usize) } == false
        {
            return Err(std::io::Error::last_os_error());
        }
        if buttons {
            Self::extend_frame(window);
        }
        Self::reframe(window)
    }

    pub fn remove(window: NativeWindow) -> std::io::Result<()> {
        use windows::Win32::{
            Graphics::Dwm::DwmExtendFrameIntoClientArea, UI::Controls::MARGINS,
            UI::Shell::RemoveWindowSubclass,
        };
        let window = window.hwnd();
        if unsafe { RemoveWindowSubclass(window, Some(Self::subclass), 0) } == false {
            return Err(std::io::Error::last_os_error());
        }
        let _ = unsafe { DwmExtendFrameIntoClientArea(window, &MARGINS::default()) };
        Self::reframe(window)
    }

    fn reframe(window: HWND) -> std::io::Result<()> {
        use windows::Win32::UI::WindowsAndMessaging::{
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
        };
        unsafe {
            SetWindowPos(
                window,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .map_err(std::io::Error::other)
    }

    fn metrics(window: HWND) -> (i32, i32) {
        use windows::Win32::UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::{SM_CXPADDEDBORDER, SM_CYCAPTION, SM_CYFRAME},
        };
        let dpi = unsafe { GetDpiForWindow(window) };
        let border = unsafe {
            GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        };
        (
            border,
            border + unsafe { GetSystemMetricsForDpi(SM_CYCAPTION, dpi) },
        )
    }

    fn extend_frame(window: HWND) {
        use windows::Win32::{Graphics::Dwm::DwmExtendFrameIntoClientArea, UI::Controls::MARGINS};
        let margins = MARGINS {
            cyTopHeight: Self::metrics(window).1,
            ..Default::default()
        };
        let _ = unsafe { DwmExtendFrameIntoClientArea(window, &margins) };
    }

    unsafe extern "system" fn subclass(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _subclass_id: usize,
        buttons: usize,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::{
            Foundation::LRESULT,
            Graphics::Dwm::DwmDefWindowProc,
            UI::{
                Shell::DefSubclassProc,
                WindowsAndMessaging::{WM_ACTIVATE, WM_DPICHANGED, WM_NCCALCSIZE, WM_NCHITTEST},
            },
        };
        let buttons = buttons != 0;
        let mut handled = LRESULT(0);
        if buttons
            && unsafe { DwmDefWindowProc(window, message, wparam, lparam, &mut handled) }.as_bool()
        {
            return handled;
        }
        match message {
            WM_NCCALCSIZE if wparam.0 != 0 => unsafe {
                Self::calculate_size(window, wparam, lparam)
            },
            WM_NCHITTEST => unsafe { Self::hit_test(window, wparam, lparam, buttons) },
            WM_ACTIVATE | WM_DPICHANGED => {
                if buttons {
                    Self::extend_frame(window);
                }
                unsafe { DefSubclassProc(window, message, wparam, lparam) }
            }
            _ => unsafe { DefSubclassProc(window, message, wparam, lparam) },
        }
    }

    unsafe fn calculate_size(
        window: HWND,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::UI::{
            Shell::DefSubclassProc,
            WindowsAndMessaging::{IsZoomed, NCCALCSIZE_PARAMS, WM_NCCALCSIZE},
        };
        let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
        let top = unsafe { (*params).rgrc[0].top };
        let result = unsafe { DefSubclassProc(window, WM_NCCALCSIZE, wparam, lparam) };
        let inset = if unsafe { IsZoomed(window) }.as_bool() {
            Self::metrics(window).0
        } else {
            0
        };
        unsafe { (*params).rgrc[0].top = top + inset };
        result
    }

    /// Without `buttons` the theme drags the window itself, so only the top
    /// resize border is claimed.
    unsafe fn hit_test(
        window: HWND,
        wparam: WPARAM,
        lparam: LPARAM,
        buttons: bool,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::{
            Foundation::{LRESULT, POINT},
            Graphics::Gdi::ScreenToClient,
            UI::{
                Shell::DefSubclassProc,
                WindowsAndMessaging::{HTCAPTION, HTCLIENT, HTTOP, IsZoomed, WM_NCHITTEST},
            },
        };
        let hit = unsafe { DefSubclassProc(window, WM_NCHITTEST, wparam, lparam) };
        if hit.0 != HTCLIENT as isize {
            return hit;
        }
        let mut point = POINT {
            x: (lparam.0 & 0xffff) as i16 as i32,
            y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
        };
        let _ = unsafe { ScreenToClient(window, &mut point) };
        let (border, caption) = Self::metrics(window);
        let zoomed = unsafe { IsZoomed(window) }.as_bool();
        LRESULT(match point.y {
            y if !zoomed && y < border => HTTOP as isize,
            y if buttons && y < caption => HTCAPTION as isize,
            _ => HTCLIENT as isize,
        })
    }
}

impl NativeWindow {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }

    unsafe fn post(self, message: u32, wparam: usize, lparam: isize) {
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(self.hwnd()),
                message,
                WPARAM(wparam),
                LPARAM(lparam),
            )
        };
    }

    unsafe fn post_logical_focus(self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            WA_ACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_SETFOCUS,
        };
        unsafe {
            self.post(WM_ACTIVATEAPP, 1, 0);
            self.post(WM_ACTIVATE, WA_ACTIVE as usize, 0);
            self.post(WM_SETFOCUS, 0, 0);
        }
    }

    pub fn forward_focus(self, focused: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{
            WA_INACTIVE, WM_ACTIVATE, WM_ACTIVATEAPP, WM_KILLFOCUS,
        };
        unsafe {
            if focused {
                self.post_logical_focus();
            } else {
                self.post(WM_KILLFOCUS, 0, 0);
                self.post(WM_ACTIVATE, WA_INACTIVE as usize, 0);
                self.post(WM_ACTIVATEAPP, 0, 0);
            }
        }
    }

    pub fn find_main(process_id: ProcessId) -> Option<Self> {
        use windows::Win32::{
            Foundation::RECT,
            UI::WindowsAndMessaging::{EnumWindows, GetClientRect, GetWindowThreadProcessId},
        };

        struct Context {
            process_id: u32,
            best: HWND,
            score: i64,
        }
        unsafe extern "system" fn callback(window: HWND, parameter: LPARAM) -> windows::core::BOOL {
            let context = unsafe { &mut *(parameter.0 as *mut Context) };
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
            if owner == context.process_id {
                let mut rect = RECT::default();
                if unsafe { GetClientRect(window, &mut rect) }.is_ok() {
                    let area =
                        i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top);
                    let style = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(
                            window,
                            windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                        )
                    } as u32;
                    let borderless =
                        style & windows::Win32::UI::WindowsAndMessaging::WS_CAPTION.0 == 0;
                    let score = area + if borderless { 1i64 << 60 } else { 0 };
                    if score > context.score {
                        context.best = window;
                        context.score = score;
                    }
                }
            }
            true.into()
        }
        let mut context = Context {
            process_id: process_id.0,
            best: HWND::default(),
            score: 0,
        };
        let _ = unsafe { EnumWindows(Some(callback), LPARAM((&raw mut context) as isize)) };
        (!context.best.0.is_null()).then_some(Self(context.best.0 as isize))
    }

    pub fn is_borderless(self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongW, WS_CAPTION};
        let style = unsafe { GetWindowLongW(self.hwnd(), GWL_STYLE) } as u32;
        style & WS_CAPTION.0 == 0
    }

    pub fn client_size(self) -> Option<(u32, u32)> {
        let mut rect = windows::Win32::Foundation::RECT::default();
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(self.hwnd(), &mut rect) }
            .is_ok()
            .then_some((
                (rect.right - rect.left).max(0) as u32,
                (rect.bottom - rect.top).max(0) as u32,
            ))
    }

    pub fn title(self) -> Option<String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetWindowTextLengthW, GetWindowTextW,
        };

        fn read(hwnd: HWND) -> Option<String> {
            let length = unsafe { GetWindowTextLengthW(hwnd) };
            if length < 0 {
                return None;
            }
            let mut title = vec![0u16; length as usize + 1];
            let copied = unsafe { GetWindowTextW(hwnd, &mut title) };
            if copied == 0 && length != 0 {
                return None;
            }
            title.truncate(copied as usize);
            Some(String::from_utf16_lossy(&title))
        }

        let child = self.hwnd();
        let root = unsafe { GetAncestor(child, GA_ROOT) };
        (!root.0.is_null())
            .then(|| read(root))
            .flatten()
            .filter(|title| !title.is_empty())
            .or_else(|| read(child))
    }

    pub fn is_process_window(self, process_id: ProcessId) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};
        let hwnd = self.hwnd();
        if unsafe { IsWindow(Some(hwnd)) } == false {
            return false;
        }
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut owner)) };
        owner == process_id.0
    }

    pub fn forward_key(self, virtual_key: u32, pressed: bool, repeat: bool) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
        let mapped = unsafe { MapVirtualKeyW(virtual_key, MAPVK_VK_TO_VSC_EX) };
        self.forward_raw_key(
            virtual_key,
            (mapped & 0xff) as u16,
            matches!((mapped >> 8) & 0xff, 0xe0 | 0xe1),
            pressed,
            repeat,
        );
    }

    pub fn keyboard_code(code: &str) -> Option<(u32, u16, bool)> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
        let virtual_key = match code {
            "Alt" => 0x12,
            "Control" => 0x11,
            "Shift" => 0x10,
            "Meta" => 0x5b,
            "Enter" => 0x0d,
            "Escape" => 0x1b,
            "Tab" => 0x09,
            "Space" => 0x20,
            "Backspace" => 0x08,
            "Delete" => 0x2e,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "ArrowLeft" => 0x25,
            "ArrowUp" => 0x26,
            "ArrowRight" => 0x27,
            "ArrowDown" => 0x28,
            "Period" => 0xbe,
            value
                if value.len() == 4
                    && value.starts_with("Key")
                    && value.as_bytes()[3].is_ascii_uppercase() =>
            {
                value.as_bytes()[3] as u32
            }
            value
                if value.len() == 6
                    && value.starts_with("Digit")
                    && value.as_bytes()[5].is_ascii_digit() =>
            {
                value.as_bytes()[5] as u32
            }
            value
                if value.len() == 7
                    && value.starts_with("Numpad")
                    && value.as_bytes()[6].is_ascii_digit() =>
            {
                0x60 + u32::from(value.as_bytes()[6] - b'0')
            }
            value if value.starts_with('F') => value[1..]
                .parse::<u32>()
                .ok()
                .filter(|number| (1..=24).contains(number))
                .map(|number| 0x6f + number)?,
            value if value.starts_with("VK_") => u32::from_str_radix(&value[3..], 16)
                .ok()
                .filter(|key| *key <= u32::from(u16::MAX))?,
            _ => return None,
        };
        let mapped = unsafe { MapVirtualKeyW(virtual_key, MAPVK_VK_TO_VSC_EX) };
        Some((
            virtual_key,
            (mapped & 0xff) as u16,
            matches!((mapped >> 8) & 0xff, 0xe0 | 0xe1),
        ))
    }

    /// Forwards a physical keyboard transition without losing the scan-code prefix
    /// supplied by Raw Input. This is important for navigation keys, whose E0
    /// prefix distinguishes them from their numeric-keypad counterparts.
    pub fn forward_raw_key(
        self,
        virtual_key: u32,
        scan_code: u16,
        extended: bool,
        pressed: bool,
        repeat: bool,
    ) {
        use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP};
        let message = if pressed { WM_KEYDOWN } else { WM_KEYUP };
        let mut lparam = 1isize | (((scan_code & 0xff) as isize) << 16);
        if extended {
            lparam |= 1 << 24;
        }
        if repeat || !pressed {
            lparam |= 1 << 30;
        }
        if !pressed {
            lparam |= 1 << 31;
        }
        unsafe { self.post(message, virtual_key as usize, lparam) };
    }

    pub fn forward_character(self, character: char) {
        use windows::Win32::UI::WindowsAndMessaging::WM_CHAR;
        let mut units = [0; 2];
        for unit in character.encode_utf16(&mut units) {
            unsafe { self.post(WM_CHAR, *unit as usize, 1) };
        }
    }

    pub fn forward_mouse_move(self, x: i32, y: i32) {
        use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
        let lparam = ((y as u16 as u32) << 16 | x as u16 as u32) as isize;
        unsafe { self.post(WM_MOUSEMOVE, 0, lparam) };
    }

    pub fn forward_mouse_button(self, button: u16, pressed: bool, x: i32, y: i32) {
        use windows::Win32::UI::WindowsAndMessaging::{
            WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONDOWN,
            WM_RBUTTONUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
        };
        let message = match (button, pressed) {
            (1, true) => WM_LBUTTONDOWN,
            (1, false) => WM_LBUTTONUP,
            (2, true) => WM_RBUTTONDOWN,
            (2, false) => WM_RBUTTONUP,
            (3, true) => WM_MBUTTONDOWN,
            (3, false) => WM_MBUTTONUP,
            (_, true) => WM_XBUTTONDOWN,
            (_, false) => WM_XBUTTONUP,
        };
        let wparam = if button >= 4 {
            ((button - 3) as usize) << 16
        } else {
            0
        };
        let lparam = ((y as u16 as u32) << 16 | x as u16 as u32) as isize;
        unsafe { self.post(message, wparam, lparam) };
    }

    pub fn forward_mouse_wheel(self, delta: i16, horizontal: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
        let message = if horizontal {
            WM_MOUSEHWHEEL
        } else {
            WM_MOUSEWHEEL
        };
        unsafe { self.post(message, (delta as u16 as usize) << 16, 0) };
    }
}
