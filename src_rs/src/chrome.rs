use gpui::{Bounds, Pixels, Window, WindowBackgroundAppearance};

pub fn backdrop() -> WindowBackgroundAppearance {
    WindowBackgroundAppearance::MicaBackdrop
}

#[cfg(windows)]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };

    let scale = window.scale_factor();
    let x = (f32::from(bounds.origin.x) * scale).round() as i32;
    let y = (f32::from(bounds.origin.y) * scale).round() as i32;
    let width = (f32::from(bounds.size.width) * scale).round() as i32;
    let height = (f32::from(bounds.size.height) * scale).round() as i32;

    let Ok(handle) = window.window_handle() else {
        window.resize(bounds.size);
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        window.resize(bounds.size);
        return;
    };
    let hwnd = handle.hwnd.get() as isize;
    // Do the Win32 call from another thread so the synchronous WM_SIZE/WM_MOVE
    // notifications don't re-enter GPUI while the app state is borrowed.
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        unsafe {
            let result = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    });
}

#[cfg(not(windows))]
pub fn set_window_rect(window: &mut Window, bounds: Bounds<Pixels>) {
    window.resize(bounds.size);
}
