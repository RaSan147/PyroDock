use gpui::{Bounds, Pixels, Window, WindowBackgroundAppearance};

pub fn backdrop() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::Transparent
}

#[cfg(windows)]
mod platform {
    use super::*;
    use raw_window_handle::RawWindowHandle;
    use std::mem::size_of;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::OnceLock;
    use std::sync::mpsc::{self, Sender};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HTBOTTOM,
        HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTTOP, HTTOPRIGHT,
        SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        SW_HIDE, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE,
        WM_NCHITTEST, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    };

    struct RectCommand {
        hwnd: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    static RESIZE_TX: OnceLock<Sender<RectCommand>> = OnceLock::new();
    static RESIZE_ENABLED: AtomicBool = AtomicBool::new(false);
    static EXPANDED_UPWARD: AtomicBool = AtomicBool::new(false);
    static NATIVE_RESIZING: AtomicBool = AtomicBool::new(false);

    pub fn set_resize_state(expanded: bool, upward: bool) {
        RESIZE_ENABLED.store(expanded, Ordering::Relaxed);
        EXPANDED_UPWARD.store(upward, Ordering::Relaxed);
    }

    pub fn is_native_resizing() -> bool {
        NATIVE_RESIZING.load(Ordering::Relaxed)
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _refdata: usize,
    ) -> LRESULT {
        if message == WM_ENTERSIZEMOVE {
            NATIVE_RESIZING.store(true, Ordering::Relaxed);
            return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        }
        if message == WM_EXITSIZEMOVE {
            NATIVE_RESIZING.store(false, Ordering::Relaxed);
            return unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        }
        if message == WM_NCHITTEST {
            let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            let code = result.0 as u32;
            if !RESIZE_ENABLED.load(Ordering::Relaxed) {
                if (HTLEFT..=HTBOTTOMRIGHT).contains(&code) || code == HTBOTTOM || code == HTTOP {
                    return LRESULT(HTCLIENT as isize);
                }
                return result;
            }
            let mut point = POINT {
                x: (lparam.0 & 0xffff) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
            };
            let _ = unsafe { ScreenToClient(hwnd, &mut point) };
            let mut rect = RECT::default();
            if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok()
                && point.x >= rect.right - 34
            {
                let upward = EXPANDED_UPWARD.load(Ordering::Relaxed);
                if upward && point.y <= 34 {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if !upward && point.y >= rect.bottom - 34 {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
            }
            return result;
        }
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    fn resize_sender() -> &'static Sender<RectCommand> {
        RESIZE_TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<RectCommand>();
            std::thread::Builder::new()
                .name("window-resize".into())
                .spawn(move || {
                    while let Ok(mut command) = rx.recv() {
                        while let Ok(next) = rx.try_recv() {
                            command = next;
                        }
                        let hwnd = HWND(command.hwnd as *mut core::ffi::c_void);
                        unsafe {
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                command.x,
                                command.y,
                                command.width,
                                command.height,
                                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                            );
                        }
                    }
                })
                .ok();
            tx
        })
    }

    fn hwnd_of(window: &Window) -> Option<isize> {
        let handle =
            <Window as raw_window_handle::HasWindowHandle>::window_handle(window).ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        Some(handle.hwnd.get())
    }

    pub fn configure(window: &Window) {
        let Some(hwnd) = hwnd_of(window) else {
            return;
        };
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), 0x5044, 0);
            // Force a borderless popup: no non-client frame means no second, outer
            // window layer / ring around the rounded dock root.
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let style = (style
                & !(WS_THICKFRAME.0
                    | WS_CAPTION.0
                    | WS_SYSMENU.0
                    | WS_MINIMIZEBOX.0
                    | WS_MAXIMIZEBOX.0))
                | WS_POPUP.0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let ex_style =
                (ex_style | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) & !WS_EX_APPWINDOW.0;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let nc_policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                &nc_policy as *const _ as *const _,
                size_of_val(&nc_policy) as u32,
            );
            disable_accent(hwnd);
        }
    }

    /// GPUI's `Transparent` window background enables acrylic on Windows. Turn the
    /// accent off again so the only visible pixels are the rounded root itself.
    fn disable_accent(hwnd: HWND) {
        use windows::core::PCSTR;
        use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        #[repr(C)]
        struct AccentPolicy {
            state: i32,
            flags: i32,
            gradient_color: u32,
            animation_id: u32,
        }
        #[repr(C)]
        struct CompositionData {
            attribute: u32,
            data: *mut core::ffi::c_void,
            size: usize,
        }
        unsafe {
            let Ok(user32) = GetModuleHandleA(PCSTR::from_raw(c"user32.dll".as_ptr() as *const u8))
            else {
                return;
            };
            let Some(proc) = GetProcAddress(
                user32,
                PCSTR::from_raw(c"SetWindowCompositionAttribute".as_ptr() as *const u8),
            ) else {
                return;
            };
            let func: unsafe extern "system" fn(HWND, *mut CompositionData) -> i32 =
                core::mem::transmute(proc);
            let mut policy = AccentPolicy {
                state: 0,
                flags: 2,
                gradient_color: 0,
                animation_id: 0,
            };
            let mut data = CompositionData {
                attribute: 0x13,
                data: &mut policy as *mut _ as *mut core::ffi::c_void,
                size: core::mem::size_of::<AccentPolicy>(),
            };
            let _ = func(hwnd, &mut data);
        }
    }

    /// Move/resize a window so its *content* ends up at `bounds`.
    ///
    /// The frame offset is measured from the live client/window rectangles instead of
    /// GPUI's cached `Window::bounds()`. The animation sends asynchronous resize commands,
    /// so cached bounds can lag a frame behind; using them here fed that lag back into the
    /// next frame's offset, which made animated moves drift and blow up the window size
    /// around DPI changes.
    pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
        let Some(hwnd) = hwnd_of(window) else {
            window.resize(bounds.size);
            return;
        };
        let scale = window.scale_factor();
        let window_hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let mut outer = RECT::default();
        let mut client = RECT::default();
        let mut client_origin = POINT { x: 0, y: 0 };
        let have_rects = unsafe {
            GetWindowRect(window_hwnd, &mut outer).is_ok()
                && GetClientRect(window_hwnd, &mut client).is_ok()
                && ClientToScreen(window_hwnd, &mut client_origin).as_bool()
        };
        let (border_left, border_top, border_width, border_height) = if have_rects {
            (
                (client_origin.x - outer.left) as f32,
                (client_origin.y - outer.top) as f32,
                ((outer.right - outer.left) - (client.right - client.left)) as f32,
                ((outer.bottom - outer.top) - (client.bottom - client.top)) as f32,
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let outer_x = f32::from(bounds.origin.x) * scale - border_left;
        let outer_y = f32::from(bounds.origin.y) * scale - border_top;
        let outer_width = f32::from(bounds.size.width) * scale + border_width;
        let outer_height = f32::from(bounds.size.height) * scale + border_height;
        let command = RectCommand {
            hwnd,
            x: outer_x.round() as i32,
            y: outer_y.round() as i32,
            width: outer_width.round() as i32,
            height: outer_height.round() as i32,
        };
        let _ = resize_sender().send(command);
    }

    /// Hide a window without destroying it yet. Used before removing popup menus so
    /// Windows can finish delivering the pending mouse-leave/hover callback while GPUI
    /// still knows about the window.
    pub fn hide_window(window: &Window) {
        let Some(hwnd) = hwnd_of(window) else {
            return;
        };
        // ShowWindow triggers WM_MOUSELEAVE synchronously. Doing that from inside an
        // input dispatch re-enters GPUI while the App is already mutably borrowed, so
        // hide from a helper thread and let the message arrive after dispatch returns.
        std::thread::spawn(move || unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_HIDE);
        });
    }

}

#[cfg(windows)]
pub fn configure_window(window: &Window) {
    platform::configure(window);
}

#[cfg(not(windows))]
pub fn configure_window(_window: &Window) {}

#[cfg(windows)]
pub fn set_resize_state(expanded: bool, upward: bool) {
    platform::set_resize_state(expanded, upward);
}

#[cfg(not(windows))]
pub fn set_resize_state(_expanded: bool, _upward: bool) {}

#[cfg(windows)]
pub fn is_native_resizing() -> bool {
    platform::is_native_resizing()
}

#[cfg(not(windows))]
pub fn is_native_resizing() -> bool {
    false
}

#[cfg(windows)]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    platform::set_window_rect(window, bounds);
}

#[cfg(not(windows))]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    window.resize(bounds.size);
}

#[cfg(windows)]
pub fn hide_window(window: &Window) {
    platform::hide_window(window);
}

#[cfg(not(windows))]
pub fn hide_window(_window: &Window) {}
