use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

const HEAD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"#;
const TAIL: &str = "</svg>";

macro_rules! define_icons {
    ($($name:literal => $body:literal),* $(,)?) => {
        pub fn icon_path(name: &str) -> &'static str {
            match name {
                $($name => concat!("icons/", $name, ".svg"),)*
                _ => "icons/dot.svg",
            }
        }

        pub fn icon_names() -> &'static [&'static str] {
            &[$($name),*]
        }

        fn svg_body(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some($body),)*
                _ => None,
            }
        }
    };
}

define_icons! {
    "gpu" => r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h2v2H6zM10 9h2v2h-2zM14 9h2v2h-2zM6 13h2v2H6zM10 13h2v2h-2zM14 13h2v2h-2z"/>"#,
    "activity" => r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#,
    "battery" => r#"<rect x="2" y="7" width="16" height="10" rx="2"/><path d="M18 10h2v4h-2"/>"#,
    "battery-low" => r#"<rect x="2" y="7" width="16" height="10" rx="2"/><path d="M18 10h2v4h-2"/><rect x="4" y="9" width="3" height="6" rx="1" fill="currentColor" stroke="none"/>"#,
    "battery-charging" => r#"<rect x="2" y="7" width="16" height="10" rx="2"/><path d="M18 10h2v4h-2"/><path d="M13 8l-4 5h3l-1 4 4-5h-3z" fill="currentColor" stroke="none"/>"#,
    "battery-full" => r#"<rect x="2" y="7" width="16" height="10" rx="2"/><path d="M18 10h2v4h-2"/><rect x="4" y="9" width="12" height="6" rx="1" fill="currentColor" stroke="none"/>"#,
    "globe" => r#"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a9 9 0 0 1 0 18M12 3a9 9 0 0 0 0 18"/>"#,
    "broadcast" => r#"<circle cx="12" cy="12" r="2"/><path d="M16.5 7.5a6.4 6.4 0 0 1 0 9M7.5 16.5a6.4 6.4 0 0 1 0-9M19.5 4.5a10.6 10.6 0 0 1 0 15M4.5 19.5a10.6 10.6 0 0 1 0-15"/>"#,
    "shield" => r#"<path d="M12 3l7 3v5c0 5-3.5 8-7 10-3.5-2-7-5-7-10V6z"/>"#,
    "monitor" => r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#,
    "refresh" => r#"<path d="M20 11a8 8 0 0 0-14.9-3M4 4v4h4M4 13a8 8 0 0 0 14.9 3M20 20v-4h-4"/>"#,
    "copy" => r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/>"#,
    "key" => r#"<circle cx="8" cy="15" r="4"/><path d="M11 12l9-9M17 6l3 3M14 9l3 3"/>"#,
    "eye" => r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#,
    "eye-off" => r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/><path d="M3 3l18 18"/>"#,
    "power" => r#"<path d="M12 3v9M6.5 6.5a8 8 0 1 0 11 0"/>"#,
    "close" => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
    "download" => r#"<path d="M12 4v12M7 11l5 5 5-5M4 20h16"/>"#,
    "upload" => r#"<path d="M12 20V8M7 13l5-5 5 5M4 4h16"/>"#,
    "thermometer" => r#"<path d="M14 14.8V5a2 2 0 1 0-4 0v9.8a4 4 0 1 0 4 0z"/>"#,
    "chevron-down" => r#"<path d="M6 9l6 6 6-6"/>"#,
    "chevron-up" => r#"<path d="M6 15l6-6 6 6"/>"#,
    "chevron-left" => r#"<path d="M15 18l-6-6 6-6"/>"#,
    "chevron-right" => r#"<path d="M9 18l6-6-6-6"/>"#,
    "dot" => r#"<circle cx="12" cy="12" r="5" fill="currentColor" stroke="none"/>"#,
    "mouse" => r#"<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>"#,
    "keyboard" => r#"<rect x="4" y="4" width="16" height="12" rx="2"/><path d="M6 6h2M9 6h2M12 6h2M15 6h2M6 9h2M9 9h2M12 9h2M15 9h2M6 12h2M9 12h2M12 12h2M15 12h2"/>"#,
    "headset" => r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="15" width="4" height="6" rx="1"/><rect x="17" y="15" width="4" height="6" rx="1"/>"#,
    "speaker" => r#"<path d="M4 9v6h4l6 4V5l-6 4z"/><path d="M16 8a5 5 0 0 1 0 8M18.5 5.5a9 9 0 0 1 0 13"/>"#,
    "phone" => r#"<rect x="7" y="2" width="10" height="20" rx="2"/><path d="M11 18h2"/>"#,
    "gamepad" => r#"<path d="M7 7h10a5 5 0 0 1 5 5v1a3 3 0 0 1-5 2l-2-2H9l-2 2a3 3 0 0 1-5-2v-1a5 5 0 0 1 5-5z"/><path d="M8 11h3M9.5 9.5v3"/><circle cx="15" cy="11" r="1" fill="currentColor" stroke="none"/><circle cx="17" cy="12.5" r="1" fill="currentColor" stroke="none"/>"#,
    "laptop" => r#"<rect x="2" y="3" width="20" height="12" rx="2"/><path d="M2 15h20M12 15v2"/>"#,
    "ups" => r#"<path fill="currentColor" fill-rule="evenodd" stroke="none" d="M5 7h14a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1zM13 9l-3 4h2l-1 3 3-4h-2z"/>"#,
    "bluetooth" => r#"<path d="M7 7l10 10-5 5V2l5 5L7 17"/>"#,
    "mic" => r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6"/>"#,
    "mic-off" => r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3M9 21h6M3 3l18 18"/>"#,
    "record" => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="4" fill="currentColor" stroke="none"/>"#,
    "search" => r#"<circle cx="11" cy="11" r="8"/><path d="M21 21l-4.3-4.3"/>"#,
    "stop" => r#"<rect x="5" y="5" width="14" height="14" rx="2.5" fill="currentColor" stroke="none"/>"#,
    "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
    "minus" => r#"<path d="M5 12h14"/>"#,
    "resize" => r#"<path d="M20 20h-8M20 20v-8M20 16h-4M16 20v-4"/>"#,
    "resize-up" => r#"<path d="M20 4h-8M20 4v8M20 8h-4M16 4v4"/>"#,
    "settings" => r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1-2.6 2.6-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21h-3.6v-.3a1.7 1.7 0 0 0-1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1L4.9 17l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3.5v-3.6h.3a1.7 1.7 0 0 0 1.5-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1 2.6-2.6.1.1a1.7 1.7 0 0 0 1.9.3 1.7 1.7 0 0 0 1-1.5V3.5h3.6v.3a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1 2.6 2.6-.1.1a1.7 1.7 0 0 0-.3 1.9 1.7 1.7 0 0 0 1.5 1h.3v3.6h-.3a1.7 1.7 0 0 0-1.5 1z"/>"#,
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let Some(name) = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg")) else {
            return Ok(None);
        };
        Ok(svg_body(name).map(|body| {
            Cow::Owned(format!("{HEAD}{body}{TAIL}").into_bytes())
        }))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(icon_names()
            .iter()
            .map(|n| SharedString::from(format!("icons/{n}.svg")))
            .collect())
    }
}