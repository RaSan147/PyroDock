use gpui::{Bounds, Pixels, Window, WindowBackgroundAppearance};

#[derive(Clone, Copy)]
pub struct WindowTarget {
    hwnd: isize,
    scale: f32,
}

impl WindowTarget {
    pub fn hwnd(self) -> isize {
        self.hwnd
    }
}

pub fn backdrop() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::Transparent
}

#[cfg(windows)]
mod platform {
    use super::*;
    use raw_window_handle::RawWindowHandle;
    use std::mem::size_of;
    use std::sync::{Mutex, OnceLock};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateRoundRectRgn, DeleteObject, HGDIOBJ, InvalidateRect, SetWindowRgn,
        UpdateWindow,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HTBOTTOMRIGHT,
        HTCLIENT, HTLEFT, SW_HIDE,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
        SetWindowPos, ShowWindow, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_NCHITTEST, WS_CAPTION,
        WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };

    struct RectCommand {
        hwnd: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    static PENDING_RECT: OnceLock<Sender<RectCommand>> = OnceLock::new();
    static NATIVE_RESIZING: AtomicBool = AtomicBool::new(false);

    fn client_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect) }.ok()?;
        Some(rect)
    }

    fn default_subclass_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    fn set_window_position(
        hwnd: HWND,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS,
    ) -> windows::core::Result<()> {
        unsafe { SetWindowPos(hwnd, None, x, y, width, height, flags) }
    }

    fn window_frame(hwnd: HWND) -> Option<(RECT, RECT, POINT)> {
        let mut outer = RECT::default();
        let mut client = RECT::default();
        let mut client_origin = POINT { x: 0, y: 0 };
        unsafe {
            GetWindowRect(hwnd, &mut outer).ok()?;
            GetClientRect(hwnd, &mut client).ok()?;
            if !ClientToScreen(hwnd, &mut client_origin).as_bool() {
                return None;
            }
        }
        Some((outer, client, client_origin))
    }

    fn set_dwm_attribute<T>(
        hwnd: HWND,
        attribute: windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE,
        value: &T,
    ) -> windows::core::Result<()> {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                value as *const T as *const core::ffi::c_void,
                size_of::<T>() as u32,
            )
        }
    }

    /// Clip the fixed window to the visible dock: a rounded rect pinned to the left
    /// edge and to the top (or the bottom, when expanded upward). Nothing outside it
    /// is composited and clicks pass through.
    ///
    /// Returns the work to run off the render pass, or `None` when unchanged.
    pub fn region_update(
        window: &Window,
        width: i32,
        height: i32,
        upward: bool,
        radius: i32,
    ) -> Option<impl FnOnce() + 'static> {
        static LAST: Mutex<Option<(isize, [i32; 5])>> = Mutex::new(None);
        let raw = hwnd_of(window)?;
        let client = client_rect(HWND(raw as *mut core::ffi::c_void))?;
        let width = width.clamp(1, client.right.max(1));
        let height = height.clamp(1, client.bottom.max(1));
        let top = if upward { client.bottom - height } else { 0 };
        // A region edge is 1-bit. Keep its corners looser than the drawn curve so it
        // never cuts the anti-aliased pixels, which would look jagged.
        let diameter = (radius / 2).clamp(0, width.min(height) / 2) * 2;
        let key = (raw, [width, top, height, diameter, client.bottom]);
        let mut last = LAST.lock().ok()?;
        if *last == Some(key) {
            return None;
        }
        *last = Some(key);
        Some(move || unsafe {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            // GDI leaves out the right and bottom edge of a round region.
            let region =
                CreateRoundRectRgn(0, top, width + 1, top + height + 1, diameter, diameter);
            // No GDI redraw: GPUI presents through DirectComposition.
            if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), false) == 0 {
                tracing::warn!("could not set rounded dock window region");
                let _ = DeleteObject(HGDIOBJ(region.0));
            }
        })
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
            return default_subclass_proc(hwnd, message, wparam, lparam);
        }
        if message == WM_EXITSIZEMOVE {
            NATIVE_RESIZING.store(false, Ordering::Relaxed);
            return default_subclass_proc(hwnd, message, wparam, lparam);
        }
        if message == WM_NCHITTEST {
            // The native window never resizes; the grip resizes the dock inside it.
            let result = default_subclass_proc(hwnd, message, wparam, lparam);
            if (HTLEFT..=HTBOTTOMRIGHT).contains(&(result.0 as u32)) {
                return LRESULT(HTCLIENT as isize);
            }
            return result;
        }
        default_subclass_proc(hwnd, message, wparam, lparam)
    }

    fn hwnd_of(window: &Window) -> Option<isize> {
        let handle = <Window as raw_window_handle::HasWindowHandle>::window_handle(window).ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        Some(handle.hwnd.get())
    }

    pub fn window_target(window: &Window) -> Option<WindowTarget> {
        Some(WindowTarget {
            hwnd: hwnd_of(window)?,
            scale: window.scale_factor(),
        })
    }

    fn resize_sender() -> &'static Sender<RectCommand> {
        PENDING_RECT.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<RectCommand>();
            std::thread::Builder::new()
                .name("window-resize".into())
                .spawn(move || {
                    while let Ok(mut command) = rx.recv() {
                        while let Ok(next) = rx.try_recv() {
                            command = next;
                        }
                        let hwnd = HWND(command.hwnd as *mut core::ffi::c_void);
                        let _ = set_window_position(
                            hwnd,
                            command.x,
                            command.y,
                            command.width,
                            command.height,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                })
                .ok();
            tx
        })
    }

    fn compute_rect(hwnd: isize, scale: f32, bounds: Bounds<Pixels>) -> RectCommand {
        let (border_left, border_top, border_width, border_height) =
            if let Some((outer, client, client_origin)) =
                window_frame(HWND(hwnd as *mut core::ffi::c_void))
            {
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
        RectCommand {
            hwnd,
            x: outer_x.round() as i32,
            y: outer_y.round() as i32,
            width: outer_width.round() as i32,
            height: outer_height.round() as i32,
        }
    }

    /// Apply a rect immediately on the calling (UI) thread and force the matching
    /// frame to be drawn right away.
    ///
    /// The animation task calls this after its entity update returns, while the App
    /// is no longer mutably borrowed, so the resulting WM_SIZE/WM_PAINT are handled
    /// synchronously and geometry and content reach the compositor together.
    pub fn set_window_rect_now(target: WindowTarget, bounds: Bounds<Pixels>) {
        let command = compute_rect(target.hwnd, target.scale, bounds);
        let hwnd = HWND(command.hwnd as *mut core::ffi::c_void);
        let _ = set_window_position(
            hwnd,
            command.x,
            command.y,
            command.width,
            command.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
        }
    }

    pub fn configure(window: &Window, content: Bounds<Pixels>) {
        let Some(hwnd) = hwnd_of(window) else {
            return;
        };
        let scale = window.scale_factor();
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), 0x5044, 0);
        }
        configure_styles(hwnd);
        let _ = set_window_position(
            hwnd,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        // Removing the thick frame enlarges the client area by the old invisible
        // border (8px per side, 4px top/bottom), making the dock UI larger than the
        // logical size GPUI laid it out for. Restore the outer rect to the original
        // content rect now that the frame is gone.
        let _ = set_window_position(
            hwnd,
            (f32::from(content.origin.x) * scale).round() as i32,
            (f32::from(content.origin.y) * scale).round() as i32,
            (f32::from(content.size.width) * scale).round() as i32,
            (f32::from(content.size.height) * scale).round() as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let dark: i32 = 1;
        let _ = set_dwm_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
        // The window region already rounds the visible strip; DWM rounding would
        // draw its shadow around the whole (mostly clipped) envelope.
        let _ = set_dwm_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND);
        let _ = set_dwm_attribute(hwnd, DWMWA_NCRENDERING_POLICY, &DWMNCRP_DISABLED);
        disable_accent(hwnd);
    }

    fn configure_styles(hwnd: HWND) {
        unsafe {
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
            let ex_style = (ex_style | WS_EX_TOOLWINDOW.0) & !(WS_EX_APPWINDOW.0 | WS_EX_TOPMOST.0);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);
            // GPUI may have already placed the popup in the topmost band; drop it so
            // fullscreen apps and games can cover the dock.
            let _ = SetWindowPos(
                hwnd,
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        set_window_icons(hwnd);
    }

    /// GPUI only registers the class's large icon; set both explicitly so the
    /// small (title/Alt+Tab/taskbar) icon is the embedded exe icon at its native size.
    fn set_window_icons(hwnd: HWND) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON,
            SM_CXSMICON, SendMessageW, WM_SETICON,
        };
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
                let px = GetSystemMetrics(metric);
                if let Ok(icon) = LoadImageW(
                    Some(module.into()),
                    windows::core::PCWSTR(1 as _),
                    IMAGE_ICON,
                    px,
                    px,
                    LR_SHARED,
                ) {
                    SendMessageW(
                        hwnd,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(icon.0 as isize)),
                    );
                }
            }
        }
    }

    /// Clear any compositor accent/backdrop again (GPUI can re-apply it when the
    /// window is shown). The envelope relies on unpainted pixels being truly
    /// transparent, so a re-applied accent shows up as a large dark ghost.
    pub fn clear_accent(window: &Window) {
        if let Some(hwnd) = hwnd_of(window) {
            disable_accent(HWND(hwnd as *mut core::ffi::c_void));
        }
    }

    /// DWM materials fill the whole window rectangle and ignore the rounded shape,
    /// so they stay off; `crate::glass` draws the backdrop inside the shape instead.
    /// Memoized so calling it every render frame is a no-op when unchanged.
    pub fn set_backdrop(window: &Window, backdrop: &str, dark: bool) {
        static LAST: Mutex<Option<(isize, String, bool)>> = Mutex::new(None);
        let Some(raw) = hwnd_of(window) else { return };
        let key = (raw, backdrop.to_ascii_lowercase(), dark);
        let Ok(mut last) = LAST.lock() else { return };
        if last.as_ref() == Some(&key) {
            return;
        }
        *last = Some(key);
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        let _ = set_dwm_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &i32::from(dark));
        let backdrop_type = windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38);
        let _ = set_dwm_attribute(hwnd, backdrop_type, &1i32);
        disable_accent(hwnd);
    }

    fn apply_accent_policy(hwnd: HWND, state: i32, flags: i32, gradient_color: u32) {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        use windows::core::PCSTR;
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
                state,
                flags,
                gradient_color,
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

    /// GPUI's `Transparent` window background enables acrylic on Windows. Turn the
    /// accent off again so the only visible pixels are the rounded root itself.
    fn disable_accent(hwnd: HWND) {
        apply_accent_policy(hwnd, 0, 2, 0);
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
        let _ = resize_sender().send(compute_rect(hwnd, scale, bounds));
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
        std::thread::spawn(move || hide_native_window(hwnd));
    }

    fn hide_native_window(hwnd: isize) {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

#[cfg(windows)]
pub fn configure_window(window: &Window, bounds: Bounds<Pixels>) {
    platform::configure(window, bounds);
}

#[cfg(not(windows))]
pub fn configure_window(_window: &Window, _bounds: Bounds<Pixels>) {}

/// true: stay above other windows; false: let fullscreen apps and games cover the dock.
pub fn set_topmost(window: &Window, topmost: bool) {
    #[cfg(windows)]
    if let Some(target) = window_target(window) {
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_NOTOPMOST, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SetWindowPos,
        };
        let hwnd = windows::Win32::Foundation::HWND(target.hwnd() as *mut _);
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: the handle belongs to the live window passed in.
        unsafe {
            let _ = SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, topmost);
}

/// true: stay above fullscreen apps/games; false (default): step aside for them.
#[cfg(windows)]
pub fn clear_accent(window: &Window) {
    platform::clear_accent(window);
}

#[cfg(not(windows))]
pub fn clear_accent(_window: &Window) {}

#[cfg(windows)]
pub fn region_update(
    window: &Window,
    width: i32,
    height: i32,
    upward: bool,
    radius: i32,
) -> Option<impl FnOnce() + 'static> {
    platform::region_update(window, width, height, upward, radius)
}

#[cfg(not(windows))]
pub fn region_update(
    _window: &Window,
    _width: i32,
    _height: i32,
    _upward: bool,
    _radius: i32,
) -> Option<fn()> {
    None
}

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
pub fn window_target(window: &Window) -> Option<WindowTarget> {
    platform::window_target(window)
}

#[cfg(not(windows))]
pub fn window_target(_window: &Window) -> Option<WindowTarget> {
    None
}

#[cfg(windows)]
pub fn set_window_rect_now(target: WindowTarget, bounds: Bounds<Pixels>) {
    platform::set_window_rect_now(target, bounds);
}

#[cfg(not(windows))]
pub fn set_window_rect_now(_target: WindowTarget, _bounds: Bounds<Pixels>) {}

#[cfg(windows)]
pub fn hide_window(window: &Window) {
    platform::hide_window(window);
}

#[cfg(not(windows))]
pub fn hide_window(_window: &Window) {}

#[cfg(windows)]
pub fn set_backdrop(window: &Window, backdrop: &str, dark: bool) {
    platform::set_backdrop(window, backdrop, dark);
}

#[cfg(not(windows))]
pub fn set_backdrop(_window: &Window, _backdrop: &str, _dark: bool) {}
