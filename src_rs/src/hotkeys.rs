use std::sync::{Arc, Mutex};
use std::time::Duration;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// Registers Ctrl+Alt+F9/F10 and pushes -1/+1 into the UI-owned queue.
pub fn spawn(queue: Arc<Mutex<Vec<i32>>>) {
    std::thread::Builder::new()
        .name("display-hotkeys".into())
        .spawn(move || {
            let manager = match GlobalHotKeyManager::new() {
                Ok(manager) => manager,
                Err(error) => {
                    tracing::warn!("global hotkeys unavailable: {error}");
                    return;
                }
            };
            let down = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F9);
            let up = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F10);
            let down_id = down.id;
            let up_id = up.id;
            if let Err(error) = manager.register(down) {
                tracing::warn!("could not register Ctrl+Alt+F9: {error}");
            }
            if let Err(error) = manager.register(up) {
                tracing::warn!("could not register Ctrl+Alt+F10: {error}");
            }

            #[cfg(windows)]
            {
                use windows::Win32::UI::WindowsAndMessaging::{
                    DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
                };
                let mut message = MSG::default();
                loop {
                    unsafe {
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                        if event.state != HotKeyState::Pressed {
                            continue;
                        }
                        let direction = if event.id == down_id {
                            -1
                        } else if event.id == up_id {
                            1
                        } else {
                            continue;
                        };
                        if let Ok(mut queue) = queue.lock() {
                            queue.push(direction);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
        })
        .ok();
}
