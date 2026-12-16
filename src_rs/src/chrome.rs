use gpui::{Bounds, Pixels, Window, WindowBackgroundAppearance};

pub fn backdrop() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::MicaBackdrop
}

#[cfg(windows)]
mod platform {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::mem::size_of;
    use std::sync::OnceLock;
    use std::sync::mpsc::{self, Sender};
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };

    struct RectCommand {
        hwnd: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    static RESIZE_TX: OnceLock<Sender<RectCommand>> = OnceLock::new();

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
        }
    }

    /// Move/resize a window so its *content* ends up at `bounds`.
    ///
    /// `Window::bounds()` is content geometry, while `SetWindowPos` works on the outer
    /// window rectangle. Measuring the current border offset keeps repeated expand/collapse
    /// cycles from shaving the width down.
    pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
        let Some(hwnd) = hwnd_of(window) else {
            window.resize(bounds.size);
            return;
        };
        let scale = window.scale_factor();
        let current = window.bounds();
        let mut outer = RECT::default();
        let have_outer = unsafe { GetWindowRect(HWND(hwnd as *mut core::ffi::c_void), &mut outer).is_ok() };
        let (border_left, border_top, border_width, border_height) = if have_outer {
            let outer_x = outer.left as f32 / scale;
            let outer_y = outer.top as f32 / scale;
            let outer_width = (outer.right - outer.left) as f32 / scale;
            let outer_height = (outer.bottom - outer.top) as f32 / scale;
            (
                f32::from(current.origin.x) - outer_x,
                f32::from(current.origin.y) - outer_y,
                outer_width - f32::from(current.size.width),
                outer_height - f32::from(current.size.height),
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        };
        let outer_x = (f32::from(bounds.origin.x) - border_left) * scale;
        let outer_y = (f32::from(bounds.origin.y) - border_top) * scale;
        let outer_width = (f32::from(bounds.size.width) + border_width) * scale;
        let outer_height = (f32::from(bounds.size.height) + border_height) * scale;
        let command = RectCommand {
            hwnd,
            x: outer_x.round() as i32,
            y: outer_y.round() as i32,
            width: outer_width.round() as i32,
            height: outer_height.round() as i32,
        };
        let _ = resize_sender().send(command);
    }
}

#[cfg(windows)]
pub fn configure_window(window: &Window) {
    platform::configure(window);
}

#[cfg(not(windows))]
pub fn configure_window(_window: &Window) {}

#[cfg(windows)]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    platform::set_window_rect(window, bounds);
}

#[cfg(not(windows))]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    window.resize(bounds.size);
}
