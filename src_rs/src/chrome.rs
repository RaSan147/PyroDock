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
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::mpsc::{self, Sender};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, CreateRectRgn, DeleteObject, HGDIOBJ, HRGN, InvalidateRect, ScreenToClient,
        SetWindowRgn, UpdateWindow,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HTBOTTOM,
        HTBOTTOMRIGHT, HTCLIENT, HTLEFT, HTTOP, HTTOPRIGHT, HTTRANSPARENT, SW_HIDE,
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
    static RESIZE_ENABLED: AtomicBool = AtomicBool::new(false);
    static EXPANDED_UPWARD: AtomicBool = AtomicBool::new(false);
    static NATIVE_RESIZING: AtomicBool = AtomicBool::new(false);
    /// Visible layer height in physical pixels; everything outside it in the
    /// envelope is transparent and must pass clicks through to the desktop.
    static VISIBLE_HEIGHT: AtomicI32 = AtomicI32::new(0);

    fn client_rect(hwnd: HWND) -> Option<RECT> {
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect) }.ok()?;
        Some(rect)
    }

    fn screen_to_client(hwnd: HWND, point: &mut POINT) -> bool {
        unsafe { ScreenToClient(hwnd, point) }.as_bool()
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

    fn create_visible_region(left: i32, top: i32, right: i32, bottom: i32) -> HRGN {
        unsafe { CreateRectRgn(left, top, right, bottom) }
    }

    fn apply_window_region(hwnd: HWND, region: HRGN) {
        unsafe {
            if SetWindowRgn(hwnd, Some(region), true) == 0 {
                let error = std::io::Error::last_os_error();
                if !DeleteObject(HGDIOBJ(region.0)).as_bool() {
                    tracing::warn!(
                        "could not release rejected dock window region: {}",
                        std::io::Error::last_os_error()
                    );
                }
                tracing::warn!("could not set rounded dock window region: {error}");
            }
        }
    }

    pub fn set_resize_state(expanded: bool, upward: bool) {
        RESIZE_ENABLED.store(expanded, Ordering::Relaxed);
        EXPANDED_UPWARD.store(upward, Ordering::Relaxed);
    }

    pub fn set_visible_height(height_px: i32, upward: bool) {
        VISIBLE_HEIGHT.store(height_px.max(1), Ordering::Relaxed);
        EXPANDED_UPWARD.store(upward, Ordering::Relaxed);
    }

    /// Clip the fixed window to the currently visible dock strip. Using a window
    /// region instead of transparent pixels means the hidden part of the envelope is
    /// not composited at all (no backdrop/shadow ghost, and clicks pass through it).
    pub fn set_visible_region(window: &Window, height_px: i32, upward: bool) {
        let Some(hwnd) = hwnd_of(window) else { return };
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let Some(rect) = client_rect(hwnd) else {
            return;
        };
        let height = height_px.clamp(1, rect.bottom.max(1));
        let (top, bottom) = if upward {
            (rect.bottom - height, rect.bottom)
        } else {
            (0, height)
        };
        let region = create_visible_region(0, top, rect.right.max(1), bottom);
        if !region.is_invalid() {
            apply_window_region(hwnd, region);
        }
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
            let mut point = POINT {
                x: (lparam.0 & 0xffff) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
            };
            let _ = screen_to_client(hwnd, &mut point);
            let (client_ok, rect) = match client_rect(hwnd) {
                Some(rect) => (true, rect),
                None => (false, RECT::default()),
            };
            let upward = EXPANDED_UPWARD.load(Ordering::Relaxed);
            let (visible_top, visible_bottom) = if client_ok {
                let visible = VISIBLE_HEIGHT
                    .load(Ordering::Relaxed)
                    .clamp(1, rect.bottom.max(1));
                if upward {
                    (rect.bottom - visible, rect.bottom)
                } else {
                    (0, visible)
                }
            } else {
                (0, i32::MAX)
            };
            if point.y < visible_top || point.y >= visible_bottom {
                return LRESULT(HTTRANSPARENT as isize);
            }
            let result = default_subclass_proc(hwnd, message, wparam, lparam);
            let code = result.0 as u32;
            if !RESIZE_ENABLED.load(Ordering::Relaxed) {
                if (HTLEFT..=HTBOTTOMRIGHT).contains(&code) || code == HTBOTTOM || code == HTTOP {
                    return LRESULT(HTCLIENT as isize);
                }
                return result;
            }
            if client_ok && point.x >= rect.right - 34 {
                if upward && point.y <= visible_top + 34 {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if !upward && point.y >= visible_bottom - 34 {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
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

    /// Apply Windows backdrop material (Mica, Acrylic, HyperGlass, Solid, None).
    /// Memoized per `(hwnd, backdrop, dark, opacity_byte)` so calling it every
    /// render frame is a no-op when unchanged.
    /// Apply Windows backdrop material (Mica, Acrylic, HyperGlass, Solid, None).
    /// ``enabled`` is true when the dock is expanded (content showing); when false
    /// (collapsed) DWM backdrop is disabled so the full-envelope DWM material does
    /// not paint a ghost rectangle above the region-clipped collapsed strip.
    /// Memoized per ``(hwnd, backdrop, dark, opacity_byte, enabled)``.
    pub fn set_backdrop(window: &Window, backdrop: &str, dark: bool, opacity: f64, enabled: bool) {
        use std::sync::{Mutex, OnceLock};
        static LAST: OnceLock<Mutex<Option<(isize, String, bool, u8, bool)>>> = OnceLock::new();
        let Some(hwnd_raw) = hwnd_of(window) else { return };
        let alpha_byte = (opacity.clamp(0.15, 1.0) * 255.0).round() as u8;
        let key = (hwnd_raw, backdrop.to_ascii_lowercase(), dark, alpha_byte, enabled);
        let cache = LAST.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = cache.lock() {
            if guard.as_ref() == Some(&key) {
                return;
            }
            *guard = Some(key.clone());
        }

        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        let dark_val: i32 = if dark { 1 } else { 0 };
        let _ = set_dwm_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_val);

        let dwm_backdrop_attr =
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(38);
        let mica_effect_attr =
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(20);

        if !enabled {
            // Collapsed: disable DWM backdrop & accent so the region-clipped strip
            // doesn't show a full-envelope DWM ghost above the dock.
            let sbt_none: i32 = 1;
            let mica_off: i32 = 0;
            let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_none);
            let _ = set_dwm_attribute(hwnd, mica_effect_attr, &mica_off);
            disable_accent(hwnd);
            return;
        }

        match backdrop.to_ascii_lowercase().as_str() {
            "none" => {
                let sbt_none: i32 = 1;
                let mica_off: i32 = 0;
                let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_none);
                let _ = set_dwm_attribute(hwnd, mica_effect_attr, &mica_off);
                disable_accent(hwnd);
            }
            "solid" => {
                let sbt_none: i32 = 1;
                let mica_off: i32 = 0;
                let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_none);
                let _ = set_dwm_attribute(hwnd, mica_effect_attr, &mica_off);
                disable_accent(hwnd);
            }
            "mica" => {
                // DWM mica provides real glass blur behind the transparent GPUI root.
                // Only active when expanded, so no ghost above the collapsed strip.
                let sbt_mica: i32 = 2;
                let mica_on: i32 = 1;
                let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_mica);
                let _ = set_dwm_attribute(hwnd, mica_effect_attr, &mica_on);
            }
            "acrylic" | "hyperglass" => {
                // Acrylic blur-behind via accent policy, tint derived from root BG + opacity.
                // rf_glass (crate::glass) also draws frost/tint/refraction inside the shape.
                let sbt_auto: i32 = 1;
                let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_auto);
                let (r, g, b) = if dark { (0x0e, 0x10, 0x15) } else { (0xee, 0xf1, 0xf6) };
                let a = (opacity.clamp(0.18, 1.0) * 0.65 * 255.0).round() as u8;
                let gradient = ((a as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
                apply_accent_policy(hwnd, 4, 2, gradient);
            }
            _ => {
                let sbt_none: i32 = 1;
                let mica_off: i32 = 0;
                let _ = set_dwm_attribute(hwnd, dwm_backdrop_attr, &sbt_none);
                let _ = set_dwm_attribute(hwnd, mica_effect_attr, &mica_off);
                disable_accent(hwnd);
            }
        }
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

/// true: stay above fullscreen apps/games; false (default): step aside for them.
#[cfg(windows)]
pub fn clear_accent(window: &Window) {
    platform::clear_accent(window);
}

#[cfg(not(windows))]
pub fn clear_accent(_window: &Window) {}

#[cfg(windows)]
pub fn set_resize_state(expanded: bool, upward: bool) {
    platform::set_resize_state(expanded, upward);
}

#[cfg(windows)]
pub fn set_visible_height(height_px: i32, upward: bool) {
    platform::set_visible_height(height_px, upward);
}

#[cfg(not(windows))]
pub fn set_resize_state(_expanded: bool, _upward: bool) {}

#[cfg(not(windows))]
pub fn set_visible_height(_height_px: i32, _upward: bool) {}

#[cfg(windows)]
pub fn set_visible_region(window: &Window, height_px: i32, upward: bool) {
    platform::set_visible_region(window, height_px, upward);
}

#[cfg(not(windows))]
pub fn set_visible_region(_window: &Window, _height_px: i32, _upward: bool) {}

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
pub fn set_backdrop(window: &Window, backdrop: &str, dark: bool, opacity: f64, enabled: bool) {
    platform::set_backdrop(window, backdrop, dark, opacity, enabled);
}

#[cfg(not(windows))]
pub fn set_backdrop(_window: &Window, _backdrop: &str, _dark: bool, _opacity: f64, _enabled: bool) {}
