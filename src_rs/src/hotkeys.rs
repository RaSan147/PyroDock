use std::sync::{Arc, Mutex};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// Registers Ctrl+Alt+F9/F10 and pushes -1/+1 into the UI-owned queue.
pub fn spawn(queue: Arc<Mutex<Vec<i32>>>) {
    if let Err(error) = std::thread::Builder::new()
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

            run_event_loop(&queue, down_id, up_id);
        })
    {
        tracing::warn!("could not start display hotkey worker: {error}");
    }
}

fn run_event_loop(queue: &Arc<Mutex<Vec<i32>>>, down_id: u32, up_id: u32) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::MSG;

        let mut message = MSG::default();
        while wait_and_dispatch_message(&mut message) {
            while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
                let Some(direction) = event_direction(&event, down_id, up_id) else {
                    continue;
                };
                match queue.lock() {
                    Ok(mut queue) => queue.push(direction),
                    Err(error) => {
                        tracing::warn!("could not queue display hotkey: {error}");
                    }
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (queue, down_id, up_id);
        tracing::warn!("display hotkeys are only supported on Windows");
    }
}

#[cfg(windows)]
fn wait_and_dispatch_message(message: &mut windows::Win32::UI::WindowsAndMessaging::MSG) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW};

    let result = unsafe { GetMessageW(message, None, 0, 0) };
    if result.0 == -1 {
        tracing::warn!(
            "could not read display hotkey message: {}",
            std::io::Error::last_os_error()
        );
        return false;
    }
    if result.0 == 0 {
        return false;
    }

    unsafe {
        DispatchMessageW(message);
    }
    true
}

fn event_direction(event: &GlobalHotKeyEvent, down_id: u32, up_id: u32) -> Option<i32> {
    if event.state != HotKeyState::Pressed {
        return None;
    }
    match event.id {
        id if id == down_id => Some(-1),
        id if id == up_id => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_only_registered_hotkey_press_events() {
        let down = GlobalHotKeyEvent {
            id: 10,
            state: HotKeyState::Pressed,
        };
        let up = GlobalHotKeyEvent {
            id: 11,
            state: HotKeyState::Pressed,
        };
        let released = GlobalHotKeyEvent {
            id: 10,
            state: HotKeyState::Released,
        };
        let unrelated = GlobalHotKeyEvent {
            id: 12,
            state: HotKeyState::Pressed,
        };

        assert_eq!(event_direction(&down, 10, 11), Some(-1));
        assert_eq!(event_direction(&up, 10, 11), Some(1));
        assert_eq!(event_direction(&released, 10, 11), None);
        assert_eq!(event_direction(&unrelated, 10, 11), None);
    }
}
