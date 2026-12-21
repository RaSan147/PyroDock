// Release builds are a GUI binary: no console window is allocated when the
// dock is launched from Explorer or the Startup shortcut. Debug builds keep
// the console so `cargo run` still shows tracing output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]
#![allow(non_snake_case)]

mod chrome;
mod config;
mod diagnostics;
mod glass;
#[path = "battery_history.rs"]
mod history;
mod hid_util;
mod hotkeys;
mod icons;
mod model;
mod plugin;
mod plugins;
mod settings;
mod theme;
mod widgets;
mod window;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::prelude::*;
use gpui::{App, Bounds, TaskExt, WindowKind, WindowOptions, point, px, size};
use gpui_platform::application;

use crate::config::Config;
use crate::icons::Assets;
use crate::window::DockView;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_target(false)
        .init();

    // GPUI drops the launch callback once it has opened the window, so a runtime merely
    // captured by that callback would be shut down immediately, cancelling the OBS worker.
    // Leak it so background tasks (OBS WebSocket polling) live for the whole process.
    let runtime = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to start tokio runtime"),
    ));

    let config = Rc::new(RefCell::new(Config::load(Config::default_path())));

    // Apply theme/font overrides from config
    let mut color_overrides = HashMap::new();
    let mut font_overrides = HashMap::new();
    let mut size_overrides = HashMap::new();
    if let Some(colors) = config.borrow().get(&["theme", "colors"]).and_then(|v| v.as_object()) {
        for (key, value) in colors {
            if let Some(s) = value.as_str() {
                if let Some(rgba) = parse_hex_color(s) {
                    color_overrides.insert(key.clone(), rgba);
                }
            }
        }
    }
    if let Some(fonts) = config.borrow().get(&["theme", "fonts"]).and_then(|v| v.as_object()) {
        for (key, value) in fonts {
            if let Some(s) = value.as_str() {
                font_overrides.insert(key.clone(), s.to_string());
            }
        }
    }
    if let Some(sizes) = config.borrow().get(&["theme", "sizes"]).and_then(|v| v.as_object()) {
        for (key, value) in sizes {
            if let Some(f) = value.as_f64() {
                size_overrides.insert(key.clone(), f as f32);
            }
        }
    }
    theme::set_config_overrides(color_overrides, font_overrides, size_overrides);

    let hotkey_queue = Arc::new(Mutex::new(Vec::new()));
    hotkeys::spawn(Arc::clone(&hotkey_queue));

    application().with_assets(Assets).run(move |cx: &mut App| {
        let fonts = vec![
            Cow::Borrowed(&include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf")[..]),
            Cow::Borrowed(&include_bytes!("../assets/fonts/IBMPlexSans-Medium.ttf")[..]),
        ];
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            tracing::warn!(%error, "failed to load embedded IBM Plex Sans");
        }
        let (anchor, expanded_height, display_id) = window::restore_geometry(&config.borrow(), cx);
        let focus_handle = cx.focus_handle();
        let obs_url_focus = cx.focus_handle();
        let obs_key_focus = cx.focus_handle();
        let all_plugins = plugins::all(
            Rc::clone(&config),
            runtime.handle(),
            focus_handle,
            obs_url_focus,
            obs_key_focus,
        );
        let view_config = Rc::clone(&config);
        let view_hotkeys = Arc::clone(&hotkey_queue);

        // Fixed window envelope: expand/collapse only animates a clipped content
        // layer inside it, so the native window never moves or resizes mid-animation.
        let envelope = if expanded_height > 0.0 {
            expanded_height
        } else {
            window::envelope_height(&all_plugins, expanded_height)
        };
        let displays = cx.displays();
        let area = display_id
            .and_then(|wanted| displays.iter().find(|display| display.id() == wanted))
            .or_else(|| displays.first())
            .map(|display| display.visible_bounds())
            .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(720.))));
        let (initial_upward, envelope_bounds) =
            window::initial_window_layout(anchor, envelope, area);
        // Downward docks open at the mini size and grow from a fixed top edge.
        // Upward docks open at the full envelope (clipped to the mini strip) so
        // expanding never has to move the window's top edge.
        let bounds = if initial_upward {
            envelope_bounds
        } else {
            anchor
        };

        cx.open_window(
            WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                titlebar: None,
                focus: true,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: true,
                // Native resizing is enabled while expanded; the window subclass
                // suppresses edge hits while collapsed so it cannot grow into a void.
                is_resizable: true,
                is_minimizable: false,
                window_background: chrome::backdrop(),
                app_id: Some("pyrodock".into()),
                window_min_size: Some(gpui::size(gpui::px(320.), gpui::px(50.))),
                display_id,
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    DockView::new(
                        cx,
                        view_config,
                        all_plugins,
                        expanded_height,
                        initial_upward,
                        bounds,
                        view_hotkeys,
                    )
                });
                view.update(cx, |this, cx| {
                    this.attach_window(window, cx);
                });
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn parse_hex_color(s: &str) -> Option<gpui::Rgba> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 && s.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    let a = if s.len() == 8 {
        u8::from_str_radix(&s[6..8], 16).ok()?
    } else {
        0xff
    };
    Some(gpui::Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: a as f32 / 255.0,
    })
}
