mod chrome;
mod config;
mod hotkeys;
mod icons;
mod plugin;
mod plugins;
mod theme;
mod widgets;
mod window;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::prelude::*;
use gpui::{App, TaskExt, WindowKind, WindowOptions};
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

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("failed to start tokio runtime");

    let config = Rc::new(RefCell::new(Config::load(Config::default_path())));
    let hotkey_queue = Arc::new(Mutex::new(Vec::new()));
    hotkeys::spawn(Arc::clone(&hotkey_queue));

    application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            let (bounds, expanded_height) = window::restore_geometry(&config.borrow(), cx);
            let focus_handle = cx.focus_handle();
            let all_plugins = plugins::all(Rc::clone(&config), runtime.handle(), focus_handle);
            let view_config = Rc::clone(&config);
            let view_hotkeys = Arc::clone(&hotkey_queue);

            cx.open_window(
                WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    focus: true,
                    show: true,
                    kind: WindowKind::PopUp,
                    is_movable: true,
                    // Native edge/top resize hit-testing would let the collapsed dock
                    // be resized into an empty void. Resizing is handled only by the
                    // footer grip while expanded.
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: chrome::backdrop(),
                    app_id: Some("powerdock".into()),
                    window_min_size: Some(gpui::size(gpui::px(320.), gpui::px(50.))),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| {
                        DockView::new(
                            cx,
                            view_config,
                            all_plugins,
                            expanded_height,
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
