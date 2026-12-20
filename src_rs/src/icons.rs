use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub fn icon_path(name: &str) -> &'static str {
    use std::sync::OnceLock;
    static PATHS: OnceLock<std::collections::HashMap<&'static str, &'static str>> = OnceLock::new();
    let map = PATHS.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        m.insert("gpu", "icons/gpu.svg");
        m.insert("activity", "icons/activity.svg");
        m.insert("battery", "icons/battery.svg");
        m.insert("battery-low", "icons/battery-low.svg");
        m.insert("battery-charging", "icons/battery-charging.svg");
        m.insert("battery-full", "icons/battery-full.svg");
        m.insert("globe", "icons/globe.svg");
        m.insert("broadcast", "icons/broadcast.svg");
        m.insert("shield", "icons/shield.svg");
        m.insert("monitor", "icons/monitor.svg");
        m.insert("refresh", "icons/refresh.svg");
        m.insert("copy", "icons/copy.svg");
        m.insert("key", "icons/key.svg");
        m.insert("eye", "icons/eye.svg");
        m.insert("eye-off", "icons/eye-off.svg");
        m.insert("power", "icons/power.svg");
        m.insert("close", "icons/close.svg");
        m.insert("download", "icons/download.svg");
        m.insert("upload", "icons/upload.svg");
        m.insert("thermometer", "icons/thermometer.svg");
        m.insert("chevron-down", "icons/chevron-down.svg");
        m.insert("chevron-up", "icons/chevron-up.svg");
        m.insert("chevron-left", "icons/chevron-left.svg");
        m.insert("chevron-right", "icons/chevron-right.svg");
        m.insert("dot", "icons/dot.svg");
        m.insert("mouse", "icons/mouse.svg");
        m.insert("keyboard", "icons/keyboard.svg");
        m.insert("headset", "icons/headset.svg");
        m.insert("speaker", "icons/speaker.svg");
        m.insert("phone", "icons/phone.svg");
        m.insert("gamepad", "icons/gamepad.svg");
        m.insert("laptop", "icons/laptop.svg");
        m.insert("ups", "icons/ups.svg");
        m.insert("bluetooth", "icons/bluetooth.svg");
        m.insert("mic", "icons/mic.svg");
        m.insert("mic-off", "icons/mic-off.svg");
        m.insert("record", "icons/record.svg");
        m.insert("stop", "icons/stop.svg");
        m.insert("plus", "icons/plus.svg");
        m.insert("minus", "icons/minus.svg");
        m.insert("resize", "icons/resize.svg");
        m.insert("resize-up", "icons/resize-up.svg");
        m.insert("settings", "icons/settings.svg");
        m
    });
    map.get(name).copied().unwrap_or("icons/dot.svg")
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(svg(path).map(|s| Cow::Owned(s.into_bytes())))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn svg(path: &str) -> Option<String> {
    let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#;
    const TAIL: &str = "</svg>";
    macro_rules! icon {
        ($body:literal) => {
            Some(format!("{HEAD}{}{TAIL}", $body))
        };
    }
    match name {
        "gpu" => icon!(
            r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h2v2H6zM10 9h2v2h-2zM14 9h2v2h-2zM6 13h2v2H6zM10 13h2v2h-2zM14 13h2v2h-2z"/>"#
        ),
        "activity" => icon!(r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#),
        "battery" => icon!(
            r#"<rect x="3" y="7" width="15" height="10" rx="1"/><path d="M18 11h2M18 13h2M18 15h2M18 9h2"/>"#
        ),
        "battery-low" => icon!(
            r#"<rect x="3" y="7" width="15" height="10" rx="1"/><path d="M18 11h2M18 13h2"/><path d="M12 12h3v2h-3z" fill="currentColor" stroke="none"/>"#
        ),
        "battery-charging" => icon!(
            r#"<rect x="3" y="7" width="15" height="10" rx="1"/><path d="M18 11h2M18 13h2M18 15h2M18 9h2"/><path d="M11 15l-2-3h4l-2-3M12 9v6"/>"#
        ),
        "battery-full" => icon!(
            r#"<rect x="3" y="7" width="15" height="10" rx="1"/><path d="M18 11h2M18 13h2M18 15h2M18 9h2"/><path d="M8 11h8v2H8z" fill="currentColor" stroke="none"/>"#
        ),
        "globe" => icon!(
            r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18"/>"#
        ),
        "broadcast" => icon!(
            r#"<circle cx="12" cy="12" r="2"/><path d="M16.5 7.5a6.4 6.4 0 0 1 0 9M7.5 16.5a6.4 6.4 0 0 1 0-9M19.5 4.5a10.6 10.6 0 0 1 0 15M4.5 19.5a10.6 10.6 0 0 1 0-15"/>"#
        ),
        "shield" => icon!(r#"<path d="M12 3l7 3v5c0 5-3.5 8-7 10-3.5-2-7-5-7-10V6z"/>"#),
        "monitor" => {
            icon!(r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#)
        }
        "refresh" => icon!(
            r#"<path d="M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4"/>"#
        ),
        "copy" => icon!(
            r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/>"#
        ),
        "eye" => icon!(
            r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
        ),
        "eye-off" => icon!(
            r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/><path d="M3 3l18 18"/>"#
        ),
        "key" => icon!(r#"<circle cx="8" cy="15" r="4"/><path d="M11 12l9-9M17 6l3 3M14 9l3 3"/>"#),
        "power" => icon!(r#"<path d="M12 3v9M6.5 6.5a8 8 0 1 0 11 0"/>"#),
        "close" => icon!(r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
        "download" => icon!(r#"<path d="M12 4v12M7 11l5 5 5-5M4 20h16"/>"#),
        "upload" => icon!(r#"<path d="M12 20V8M7 13l5-5 5 5M4 4h16"/>"#),
        "thermometer" => icon!(r#"<path d="M14 14.8V5a2 2 0 1 0-4 0v9.8a4 4 0 1 0 4 0z"/>"#),
        "chevron-down" => icon!(r#"<path d="M6 9l6 6 6-6"/>"#),
        "chevron-up" => icon!(r#"<path d="M6 15l6-6 6 6"/>"#),
        "chevron-left" => icon!(r#"<path d="M15 18l-6-6 6-6"/>"#),
        "chevron-right" => icon!(r#"<path d="M9 18l6-6-6-6"/>"#),
        "dot" => icon!(r#"<circle cx="12" cy="12" r="5" fill="currentColor" stroke="none"/>"#),
        "mouse" => icon!(
            r#"<path d="M12 6a3 3 0 1 0 0 6 3 3 0 0 0 0-6z"/><path d="M9 12l2 4M15 12l2 4M12 6l-1-4"/>"#
        ),
        "keyboard" => icon!(
            r#"<rect x="4" y="4" width="16" height="12" rx="2"/><path d="M6 6h2M9 6h2M12 6h2M15 6h2M6 9h2M9 9h2M12 9h2M15 9h2M6 12h2M9 12h2M12 12h2M15 12h2"/>"#
        ),
        "headset" => icon!(
            r#"<path d="M3 12a9 9 0 0 1 9 9 9 9 0 0 1 9-9M3 12V9a4 4 0 0 1 4-4h8a4 4 0 0 1 4 4v3M3 12v3a4 4 0 0 0 4 4h-4" stroke-linecap="round"/>"#
        ),
        "speaker" => icon!(
            r#"<rect x="4" y="7" width="16" height="10" rx="1"/><circle cx="12" cy="12" r="2"/><path d="M8.5 10.5a2.5 2.5 0 0 1 7 0M12 15a1 1 0 0 1-1-1v-2a1 1 0 0 1 2 0v2a1 1 0 0 1-1 1z"/>"#
        ),
        "phone" => icon!(
            r#"<path d="M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z"/><path d="M12 12s-3 2-4 4M9.5 9.5c-2.1 2.1-2.1 5.5 0 7.6M16.5 4.5c2.1-2.1 5.5-2.1 7.6 0"/>"#
        ),
        "gamepad" => icon!(
            r#"<rect x="4" y="5" width="16" height="14" rx="2"/><circle cx="8" cy="9" r="1"/><circle cx="12" cy="9" r="1"/><circle cx="16" cy="9" r="1"/><circle cx="10" cy="13" r="1"/><path d="M6 15a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2"/>"#
        ),
        "laptop" => icon!(
            r#"<rect x="2" y="3" width="20" height="12" rx="2"/><path d="M2 15h20M12 15v2"/>"#
        ),
        "ups" => icon!(
            r#"<rect x="4" y="7" width="16" height="10" rx="1"/><path d="M8 11h8v2H8zM12 9v2M12 13v-2"/>"#
        ),
        "bluetooth" => icon!(
            r#"<path d="M12 4v4l5 2.5-5 2.5v4l-5-2.5 5-2.5v-4z"/>"#
        ),
        "mic" => icon!(
            r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6"/>"#
        ),
        "mic-off" => icon!(
            r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6M3 3l18 18"/>"#
        ),
        "record" => icon!(
            r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="currentColor" stroke="none"/>"#
        ),
        "stop" => icon!(
            r#"<rect x="5" y="5" width="14" height="14" rx="2.5" fill="currentColor" stroke="none"/>"#
        ),
        "plus" => icon!(r#"<path d="M12 5v14M5 12h14"/>"#),
        "minus" => icon!(r#"<path d="M5 12h14"/>"#),
        "resize" => icon!(r#"<path d="M20 20h-8M20 20v-8M20 16h-4M16 20v-4"/>"#),
        "resize-up" => icon!(r#"<path d="M20 4h-8M20 4v8M20 8h-4M16 4v4"/>"#),
        "settings" => icon!(
            r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1-2.6 2.6-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21h-3.6v-.3a1.7 1.7 0 0 0-1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1L4.9 17l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3.5v-3.6h.3a1.7 1.7 0 0 0 1.5-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1 2.6-2.6.1.1a1.7 1.7 0 0 0 1.9.3 1.7 1.7 0 0 0 1-1.5V3.5h3.6v.3a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1 2.6 2.6-.1.1a1.7 1.7 0 0 0-.3 1.9 1.7 1.7 0 0 0 1.5 1h.3v3.6h-.3a1.7 1.7 0 0 0-1.5 1z"/>"#
        ),
        _ => None,
    }
}
