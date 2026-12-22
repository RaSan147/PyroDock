use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, DisplayId, FocusHandle,
    MouseButton, MouseDownEvent, Pixels, Point, SharedString, Subscription, TaskExt, Window,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowHandle, WindowKind,
    WindowOptions, div, point, px, size, svg,
};
use gpui_component::input::{Escape, InputEvent, InputState};
use serde_json::Value;

use crate::chrome;
use crate::config::Config;
use crate::icons::icon_path;
use crate::plugin::{MenuEntry, Plugin, SettingKind, Status};
use crate::settings::{render_settings_panel, SettingsPanelState};
use crate::theme::{self, color, font, radius};
use crate::widgets::{self, icon_box};

pub const COLLAPSED_HEIGHT: f32 = 50.0;
const TILE_GAP: f32 = 5.0;
const MIN_EXPANDED_HEIGHT: f32 = 130.0;
const DEFAULT_EXPANDED_HEIGHT: f32 = 300.0;
const MIN_WIDTH: f32 = 320.0;
const DEFAULT_WIDTH: f32 = 440.0;
const MAX_WIDTH: f32 = 680.0;
const FOOTER_HEIGHT: f32 = 32.0;
const TILE_BASE_HEIGHT: f32 = 54.0;
const ANIMATION_MIN_MS: f32 = 140.0;
const ANIMATION_MAX_MS: f32 = 240.0;

#[derive(Clone, Copy)]
struct Reveal {
    from: f32,
    to: f32,
    frame: u32,
    frames: u32,
}

#[derive(Clone)]
enum MenuCommand {
    Plugin(&'static str, String),
    TogglePill(&'static str),
    ToggleExpand,
    Quit,
    ComboSelect(String),
}

#[derive(Clone)]
struct ContextMenuItem {
    label: String,
    command: Option<MenuCommand>,
    separator: bool,
    disabled: bool,
}

impl ContextMenuItem {
    fn action(label: impl Into<String>, command: MenuCommand) -> Self {
        Self {
            label: label.into(),
            command: Some(command),
            separator: false,
            disabled: false,
        }
    }

    fn separator() -> Self {
        Self {
            label: String::new(),
            command: None,
            separator: true,
            disabled: false,
        }
    }
}

struct SliderDrag {
    plugin_id: &'static str,
    control: &'static str,
    bounds: Bounds<Pixels>,
    value: i32,
}

/// Grip drag: pointer position and dock size when the button went down.
#[derive(Clone, Copy)]
struct ResizeDrag {
    start: Point<Pixels>,
    width: f32,
    height: f32,
}

pub struct DockView {
    config: Rc<RefCell<Config>>,
    pub(crate) plugins: Vec<Box<dyn Plugin>>,
    expanded: bool,
    expanded_upward: bool,
    /// Last full-dock expand height. A pill opening one plugin must not replace this.
    expanded_height: f32,
    expanded_height_manual: bool,
    /// Height the current expanded content is laid out at (dock or one plugin).
    layout_height: f32,
    /// Height of the visible content layer inside the fixed window envelope.
    visual_height: f32,
    reveal: Option<Reveal>,
    resize_drag: Option<ResizeDrag>,
    active_plugin: Option<&'static str>,
    dock_window: Option<WindowHandle<DockView>>,
    menu_window_count: usize,
    /// Clicks that fall through a just-closed menu are ignored until this instant.
    suppress_clicks_until: Instant,
    slider_drag: Option<SliderDrag>,
    subscriptions: Vec<Subscription>,
    pending_initial_expand: bool,
    /// Set while the expand/collapse geometry animation is running.
    animating: bool,
    /// Settings panel state; when Some, the settings page is shown instead of tiles.
    pub(crate) settings_panel: Option<SettingsPanelState>,
    /// Callback invoked when a setting combo menu selection is made.
    pending_combo_callback: Option<Box<dyn Fn(&mut DockView, &mut Context<Self>, String)>>,
    /// Scale factor last seen for this window, used to detect monitor DPI changes.
    last_scale_factor: f32,
    /// Topmost state currently applied to the native window.
    topmost: Option<bool>,
    /// Set once the deferred window setup has run; it would undo earlier changes.
    window_ready: bool,
    /// Logical width the dock should keep when it is moved between monitors.
    logical_width: f32,
    logical_height: f32,
    initial_bounds: Bounds<Pixels>,
}

pub fn restore_geometry(config: &Config, cx: &App) -> (Bounds<Pixels>, f32, Option<DisplayId>) {
    let primary = cx.primary_display();
    let primary_id = primary.as_ref().map(|display| display.id());
    let default_area = primary
        .as_ref()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(720.))));
    let default_bounds = Bounds::new(
        default_area.origin + point(px(40.), px(40.)),
        size(px(DEFAULT_WIDTH), px(COLLAPSED_HEIGHT)),
    );

    let saved = config
        .get(&["window", "geometry"])
        .and_then(Value::as_array);
    let Some(saved) = saved.filter(|array| array.len() == 4) else {
        return (default_bounds, DEFAULT_EXPANDED_HEIGHT, primary_id);
    };
    let numbers: Vec<f32> = saved
        .iter()
        .filter_map(|value| value.as_f64().map(|n| n as f32))
        .collect();
    if numbers.len() != 4 {
        return (default_bounds, 0.0, primary_id);
    }
    let (x, y, width, height) = (numbers[0], numbers[1], numbers[2], numbers[3]);
    let width = width.clamp(MIN_WIDTH, MAX_WIDTH);
    let expanded_height = if height >= MIN_EXPANDED_HEIGHT {
        height
    } else {
        0.0
    };
    let displays = cx.displays();
    let saved_display = config
        .get(&["window", "display"])
        .and_then(Value::as_str)
        .map(str::to_owned);
    let center = point(px(x + width / 2.0), px(y + COLLAPSED_HEIGHT / 2.0));
    let display = saved_display
        .as_deref()
        .and_then(|wanted| {
            displays.iter().find(|display| {
                display.uuid().ok().map(|uuid| uuid.to_string()).as_deref() == Some(wanted)
            })
        })
        .or_else(|| {
            displays.iter().find(|display| {
                let area = display.visible_bounds();
                let left = f32::from(area.origin.x);
                let top = f32::from(area.origin.y);
                let right = left + f32::from(area.size.width);
                let bottom = top + f32::from(area.size.height);
                let cx = f32::from(center.x);
                let cy = f32::from(center.y);
                cx >= left && cx < right && cy >= top && cy < bottom
            })
        })
        .cloned();
    let Some(display) = display else {
        return (default_bounds, 0.0, primary_id);
    };
    (
        Bounds::new(point(px(x), px(y)), size(px(width), px(COLLAPSED_HEIGHT))),
        expanded_height,
        Some(display.id()),
    )
}

/// Place the fixed envelope around the collapsed mini-dock and choose the
/// expansion direction from where the mini actually sits.
pub fn initial_window_layout(
    anchor: Bounds<Pixels>,
    area: Bounds<Pixels>,
) -> (bool, Bounds<Pixels>) {
    let x = f32::from(anchor.origin.x);
    let y = f32::from(anchor.origin.y);
    let area_top = f32::from(area.origin.y);
    let area_bottom = area_top + f32::from(area.size.height);
    let space_below = area_bottom - y;
    let space_above = y + COLLAPSED_HEIGHT - area_top;
    let upward = space_above > space_below;
    let available = if upward { space_above } else { space_below };
    let height = available.max(COLLAPSED_HEIGHT);
    let top = if upward {
        y + COLLAPSED_HEIGHT - height
    } else {
        y
    };
    (
        upward,
        Bounds::new(point(px(x), px(top)), size(px(MAX_WIDTH), px(height))),
    )
}

fn envelope_bounds(anchor: Bounds<Pixels>, height: f32, upward: bool) -> Bounds<Pixels> {
    let x = f32::from(anchor.origin.x);
    let y = f32::from(anchor.origin.y);
    let top = if upward {
        y + COLLAPSED_HEIGHT - height
    } else {
        y
    };
    Bounds::new(point(px(x), px(top)), size(px(MAX_WIDTH), px(height)))
}

impl DockView {
    pub fn new(
        cx: &mut Context<Self>,
        config: Rc<RefCell<Config>>,
        mut plugins: Vec<Box<dyn Plugin>>,
        expanded_height: f32,
        initial_upward: bool,
        initial_bounds: Bounds<Pixels>,
        width: f32,
        hotkey_queue: Arc<Mutex<Vec<i32>>>,
    ) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let handle = match this.update(cx, |this, _cx| this.dock_window) {
                    Ok(handle) => handle,
                    Err(_) => break,
                };
                let Some(handle) = handle else {
                    continue;
                };
                let updated = handle.update(cx, |dock, window, cx| {
                    if !window.is_window_active() && dock.menu_window_count == 0 {
                        dock.collapse(window, cx);
                    }
                    for plugin in dock.plugins.iter_mut() {
                        plugin.tick(cx);
                    }
                    if !dock.animating
                        && dock.resize_drag.is_none()
                        && !chrome::is_native_resizing()
                    {
                        dock.save_config();
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let hotkey_state = Arc::clone(&hotkey_queue);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let directions: Vec<i32> = match hotkey_state.lock() {
                    Ok(mut queue) => std::mem::take(&mut *queue),
                    Err(_) => break,
                };
                if directions.is_empty() {
                    continue;
                }
                let updated = this.update(cx, |this, cx| {
                    let Some(plugin) = this
                        .plugins
                        .iter_mut()
                        .find(|plugin| plugin.id() == "display")
                    else {
                        return;
                    };
                    for direction in directions {
                        plugin.perform(
                            if direction > 0 {
                                "scale_up"
                            } else {
                                "scale_down"
                            },
                            cx,
                        );
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Charts ease toward the newest sample over a full sample interval, so repaint
        // them at ~30 fps while the dock is open.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let updated = this.update(cx, |this, cx| {
                    if this.shows_content() {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        let saved_manual = config.borrow().get_bool(&["window", "manual_height"]);
        let first_launch =
            saved_manual.is_none() && config.borrow().get(&["window", "geometry"]).is_none();
        if first_launch {
            config
                .borrow_mut()
                .set(&["window", "manual_height"], Value::Bool(true));
        }
        let expanded_height_manual = saved_manual.unwrap_or(first_launch);

        let order: Vec<String> = config
            .borrow()
            .get(&["window", "order"])
            .and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        // Stable: plugins missing from the saved order keep their default position.
        plugins.sort_by_key(|plugin| {
            order
                .iter()
                .position(|id| id == plugin.id())
                .unwrap_or(usize::MAX)
        });

        Self {
            config,
            plugins,
            expanded: false,
            expanded_upward: initial_upward,
            expanded_height,
            expanded_height_manual,
            layout_height: expanded_height,
            visual_height: COLLAPSED_HEIGHT,
            reveal: None,
            resize_drag: None,
            active_plugin: None,
            dock_window: None,
            menu_window_count: 0,
            suppress_clicks_until: Instant::now(),
            slider_drag: None,
            subscriptions: Vec::new(),
            pending_initial_expand: false,
            animating: false,
            settings_panel: None,
            pending_combo_callback: None,
            last_scale_factor: 1.0,
            topmost: None,
            window_ready: false,
            logical_width: width,
            logical_height: f32::from(initial_bounds.size.height),
            initial_bounds,
        }
    }

    pub fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        chrome::configure_window(window, self.initial_bounds);
        self.dock_window = window.window_handle().downcast::<DockView>();
        self.last_scale_factor = window.scale_factor();
        // GPUI may re-apply the window backdrop when it is first shown; clear it again
        // so the empty part of the envelope stays transparent instead of a dark ghost.
        let initial_bounds = self.initial_bounds;
        let weak_ready = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let target = cx.update(|window, _cx| {
                    chrome::clear_accent(window);
                    chrome::window_target(window)
                });
                // GPUI applies its own initial placement after our configure hook;
                // re-apply the intended logical rect now that the window is shown.
                if let Ok(Some(target)) = target {
                    chrome::set_window_rect_now(target, initial_bounds);
                }
                weak_ready
                    .update(cx, |this, cx| {
                        this.window_ready = true;
                        cx.notify();
                    })
                    .ok();
            })
            .detach();
        let bounds_subscription = cx.observe_window_bounds(window, |this, window, cx| {
            this.on_window_bounds_changed(window, cx);
        });
        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && this.menu_window_count == 0 {
                this.collapse(window, cx);
            }
        });
        self.subscriptions.push(bounds_subscription);
        self.subscriptions.push(activation_subscription);

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            weak.update(cx, |this, cx| {
                this.save_config();
                this.dispose();
                cx.notify();
            })
            .ok();
            true
        });

        for input in self.plugins.iter().flat_map(|plugin| plugin.inputs()) {
            let subscription = cx.subscribe_in(
                &input,
                window,
                |this: &mut DockView, input, event: &InputEvent, _window, cx| {
                    for plugin in this.plugins.iter_mut() {
                        if plugin.inputs().contains(input) {
                            plugin.input_event(input, event, cx);
                        }
                    }
                    this.save_config();
                    cx.notify();
                },
            );
            self.subscriptions.push(subscription);
        }

        let (theme, accent, start_expanded) = {
            let config = self.config.borrow();
            let text = |key| {
                config
                    .get(&["app", key])
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            (
                text("theme"),
                text("accent"),
                config.get_bool(&["app", "start_expanded"]).unwrap_or(false),
            )
        };
        if theme.is_some() || accent.is_some() {
            self.apply_theme(theme.as_deref(), accent.as_deref(), None, None, cx);
        }
        widgets::sync_input_theme(theme.as_deref() == Some("light"), cx);
        if start_expanded && !self.plugins.is_empty() {
            self.pending_initial_expand = true;
            cx.notify();
        }
    }

    pub fn plugin_action(
        &mut self,
        plugin_id: &'static str,
        action: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.clicks_suppressed() {
            return;
        }
        if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
            plugin.perform(action, cx);
        }
        self.save_config();
        cx.notify();
    }

    fn plugin_primary(&mut self, plugin_id: &'static str, cx: &mut Context<Self>) {
        if self.clicks_suppressed() {
            return;
        }
        if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
            plugin.primary(cx);
        }
        self.save_config();
        cx.notify();
    }

    fn clicks_suppressed(&self) -> bool {
        Instant::now() < self.suppress_clicks_until
    }

    fn suppress_clicks(&mut self) {
        self.suppress_clicks_until = Instant::now() + Duration::from_millis(350);
    }

    fn on_window_bounds_changed(&mut self, window: &mut Window, cx: &App) {
        if self.reveal.is_some() {
            return;
        }
        let bounds = window.bounds();
        let scale = window.scale_factor();
        if (scale - self.last_scale_factor).abs() > 0.001 {
            self.last_scale_factor = scale;
            let anchor_y = self.collapsed_anchor_y(bounds);
            let anchor = Bounds::new(
                point(px(f32::from(bounds.origin.x)), px(anchor_y)),
                size(px(self.logical_width), px(COLLAPSED_HEIGHT)),
            );
            let height = self.logical_height.max(COLLAPSED_HEIGHT);
            chrome::set_window_rect(
                window,
                envelope_bounds(anchor, height, self.expanded_upward),
            );
            return;
        }
        self.logical_height = f32::from(bounds.size.height);
        self.remember_geometry(window);
        self.remember_display(window, cx);
    }

    fn remember_geometry(&mut self, window: &Window) {
        self.remember_geometry_bounds(window.bounds());
    }

    fn remember_display(&mut self, window: &Window, cx: &App) {
        let Some(display) = window.display(cx) else {
            return;
        };
        let Ok(uuid) = display.uuid() else {
            return;
        };
        self.config
            .borrow_mut()
            .set(&["window", "display"], Value::String(uuid.to_string()));
    }

    fn remember_geometry_bounds(&mut self, bounds: Bounds<Pixels>) {
        let x = f64::from(f32::from(bounds.origin.x));
        let y_raw = f32::from(bounds.origin.y);
        let height_raw = f32::from(bounds.size.height);
        // Persist the collapsed mini-dock anchor, not the envelope bounds.
        let anchor_y = if self.expanded_upward {
            y_raw + height_raw - COLLAPSED_HEIGHT
        } else {
            y_raw
        };
        let y = f64::from(anchor_y);
        let width = f64::from(self.logical_width);
        let height = f64::from(if self.expanded_height > 0.0 {
            self.expanded_height
        } else {
            self.visual_height
        });
        let mut config = self.config.borrow_mut();
        config.set(
            &["window", "geometry"],
            Value::Array(vec![
                Value::from(x),
                Value::from(y),
                Value::from(width),
                Value::from(height),
            ]),
        );
    }

    /// Whether the tiles/footer should be part of the render tree.
    ///
    /// The content stays mounted while collapsing so the window can clip it
    /// smoothly instead of having it vanish on the first animated frame.
    fn shows_content(&self) -> bool {
        self.expanded || self.animating
    }

    /// Fill alpha over the glass, collapsed and expanded alike: clear while the
    /// glass draws the backdrop, the configured opacity otherwise.
    fn glass_root_alpha(&self, opacity_val: f64) -> f64 {
        if crate::glass::is_on() {
            0.0
        } else {
            opacity_val.clamp(0.2, 1.0)
        }
    }

    fn start_reveal(&mut self, to: f32, cx: &mut Context<Self>) {
        let from = self.visual_height;
        let animations = self.config.borrow().get_bool(&["app", "animations"]);
        if !animations.unwrap_or(true) || cx.reduce_motion() || (to - from).abs() < 0.5 {
            self.visual_height = to;
            self.reveal = None;
            self.animating = false;
            return;
        }
        let distance = (to - from).abs();
        let duration =
            (ANIMATION_MIN_MS + distance * 0.22).clamp(ANIMATION_MIN_MS, ANIMATION_MAX_MS);
        let frames = ((duration / (1000.0 / 60.0)).ceil() as u32).max(1);
        self.reveal = Some(Reveal {
            from,
            to,
            frame: 1,
            frames,
        });
        self.animating = true;
    }

    fn advance_reveal(&mut self, window: &mut Window) {
        let Some(reveal) = self.reveal else { return };
        let progress = (reveal.frame as f32 / reveal.frames as f32).clamp(0.0, 1.0);
        let eased = if progress < 0.5 {
            4.0 * progress * progress * progress
        } else {
            1.0 - (-2.0 * progress + 2.0).powi(3) / 2.0
        };
        self.visual_height = reveal.from + (reveal.to - reveal.from) * eased;
        if reveal.frame >= reveal.frames {
            self.visual_height = reveal.to;
            self.reveal = None;
            self.animating = false;
        } else {
            self.reveal = Some(Reveal {
                frame: reveal.frame + 1,
                ..reveal
            });
            window.request_animation_frame();
        }
    }

    pub(crate) fn save_config(&mut self) {
        {
            let mut config = self.config.borrow_mut();
            config.set(&["window", "expanded"], Value::Bool(self.expanded));
            let _ = config.save();
        }
    }

    fn dispose(&mut self) {
        for plugin in self.plugins.iter_mut() {
            plugin.dispose();
        }
    }

    pub fn pill_enabled(&self, plugin_id: &str) -> bool {
        self.config
            .borrow()
            .get_bool(&["window", "pills", plugin_id])
            .unwrap_or(false)
    }

    pub fn set_pill_enabled(&mut self, plugin_id: &str, enabled: bool) {
        self.config
            .borrow_mut()
            .set(&["window", "pills", plugin_id], Value::Bool(enabled));
        self.save_config();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_panel = Some(SettingsPanelState::new(
            &self.plugins,
            &self.config.borrow(),
            window,
            cx,
        ));
        cx.notify();
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        // Leaving the page must not drop a value that is still being typed.
        if let Some(panel) = self.settings_panel.take() {
            for (plugin_id, key) in panel.field_keys() {
                if let Some(text) = panel.field_text(plugin_id, key, cx) {
                    self.apply_plugin_setting(plugin_id, key, &text, cx);
                }
            }
        }
        cx.notify();
    }

    pub fn apply_plugin_setting(
        &mut self,
        plugin_id: &'static str,
        key: &'static str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
            let Some(field) = plugin.settings_fields().into_iter().find(|f| f.key == key) else {
                return;
            };
            let value = match field.kind {
                SettingKind::Int => match text.trim().parse::<f64>() {
                    Ok(n) => Value::from(n.clamp(field.minimum, field.maximum) as i64),
                    Err(_) => return,
                },
                _ => Value::String(text.to_string()),
            };
            plugin.apply_settings(&[(key, value)], cx);
        }
        self.save_config();
        cx.notify();
    }

    pub fn tile_enabled(&self, plugin_id: &str) -> bool {
        self.config
            .borrow()
            .get_bool(&["window", "tiles", plugin_id])
            .unwrap_or(true)
    }

    pub fn set_tile_enabled(&mut self, plugin_id: &str, enabled: bool, cx: &mut Context<Self>) {
        self.config
            .borrow_mut()
            .set(&["window", "tiles", plugin_id], Value::Bool(enabled));
        self.save_config();
        cx.notify();
    }

    pub fn move_plugin(&mut self, plugin_id: &str, down: bool, cx: &mut Context<Self>) {
        let Some(from) = self.plugins.iter().position(|p| p.id() == plugin_id) else {
            return;
        };
        let to = if down { from + 1 } else { from.wrapping_sub(1) };
        if to >= self.plugins.len() {
            return;
        }
        self.plugins.swap(from, to);
        let order = self.plugins.iter().map(|p| Value::from(p.id())).collect();
        self.config
            .borrow_mut()
            .set(&["window", "order"], Value::Array(order));
        self.save_config();
        cx.notify();
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut config = self.config.borrow_mut();
        config.set(&["app", "animations"], Value::Bool(enabled));
        drop(config);
        self.save_config();
        cx.notify();
    }

    pub fn set_always_on_top(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut config = self.config.borrow_mut();
        config.set(&["app", "always_on_top"], Value::Bool(enabled));
        drop(config);
        self.save_config();
        cx.notify();
    }

    pub fn apply_theme(
        &mut self,
        theme: Option<&str>,
        accent: Option<&str>,
        opacity: Option<f64>,
        backdrop: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.config.borrow_mut();
        if let Some(t) = theme {
            config.set(&["app", "theme"], Value::String(t.to_string()));
        }
        if let Some(a) = accent {
            config.set(&["app", "accent"], Value::String(a.to_string()));
        }
        if let Some(o) = opacity {
            config.set(&["app", "opacity"], Value::from(o));
        }
        if let Some(b) = backdrop {
            config.set(&["app", "backdrop"], Value::String(b.to_string()));
        }
        let theme_name = config
            .get(&["app", "theme"])
            .and_then(|v| v.as_str())
            .unwrap_or("dark")
            .to_string();
        let accent_name = config
            .get(&["app", "accent"])
            .and_then(|v| v.as_str())
            .unwrap_or("blue")
            .to_string();
        let opacity_val = config
            .get(&["app", "opacity"])
            .and_then(|v| v.as_f64())
            .unwrap_or(0.86);
        let backdrop_name = config
            .get(&["app", "backdrop"])
            .and_then(|v| v.as_str())
            .unwrap_or("mica")
            .to_string();
        drop(config);
        self.save_config();

        let mut colors = theme::theme_colors(&theme_name);
        if let Some((_, _, accent_rgba)) = theme::ACCENT_CHOICES
            .iter()
            .find(|(k, _, _)| *k == accent_name)
        {
            colors.insert("accent".to_string(), *accent_rgba);
        }
        if let Some(bg) = colors.get_mut("root_bg") {
            let alpha = match backdrop_name.to_ascii_lowercase().as_str() {
                "none" => 0.0,
                "solid" => opacity_val.clamp(0.2, 1.0),
                _ => self.glass_root_alpha(opacity_val),
            };
            bg.a = alpha as f32;
        }
        theme::set_config_overrides(colors, Default::default(), Default::default());
        widgets::sync_input_theme(theme_name == "light", cx);
        cx.notify();
    }

    pub fn open_setting_combo<F>(
        &mut self,
        _config_key: &'static str,
        key: &'static str,
        choices: Vec<(&'static str, &'static str)>,
        current: &str,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
        on_select: F,
    ) where
        F: Fn(&mut DockView, &mut Context<Self>, String) + 'static,
    {
        let _ = key;
        self.pending_combo_callback = Some(Box::new(on_select));
        let items: Vec<ContextMenuItem> = choices
            .into_iter()
            .map(|(k, v)| {
                let selected = k == current;
                ContextMenuItem::action(
                    if selected {
                        format!("{v}  ·")
                    } else {
                        v.to_string()
                    },
                    MenuCommand::ComboSelect(k.to_string()),
                )
            })
            .collect();
        self.open_menu_window(items, position, window, cx, false);
    }

    fn tile_height(plugin: &dyn Plugin) -> f32 {
        TILE_BASE_HEIGHT + plugin.detail_height()
    }

    fn content_height_for(&self, active: Option<&'static str>) -> f32 {
        let mut total = 0.0;
        let mut count = 0;
        for plugin in &self.plugins {
            let shown = active.map_or_else(|| self.tile_enabled(plugin.id()), |id| plugin.id() == id);
            if !shown {
                continue;
            }
            total += Self::tile_height(plugin.as_ref());
            count += 1;
        }
        if count > 1 {
            total += (count - 1) as f32 * TILE_GAP;
        }
        COLLAPSED_HEIGHT + total + 6.0 + FOOTER_HEIGHT
    }

    fn expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.plugins.is_empty() {
            return;
        }
        let bounds = window.bounds();
        let y = self.collapsed_anchor_y(bounds);
        let mut upward = self.expanded_upward;
        let content = self.content_height_for(self.active_plugin);
        let desired = if self.active_plugin.is_some() {
            content.max(120.0)
        } else if self.expanded_height_manual && self.expanded_height > 0.0 {
            self.expanded_height.max(MIN_EXPANDED_HEIGHT)
        } else {
            content.max(MIN_EXPANDED_HEIGHT)
        };
        let area = window
            .display(cx)
            .or_else(|| cx.primary_display())
            .map(|display| display.visible_bounds())
            .unwrap_or(bounds);
        let area_top = f32::from(area.origin.y);
        let area_bottom = area_top + f32::from(area.size.height);
        let space_above = (y + COLLAPSED_HEIGHT) - area_top;
        let space_below = area_bottom - y;
        // Starting from the collapsed, resting mini dock, decide the side from where
        // the dock actually is on its current display (top of screen -> expand down).
        // While expanded/animating the direction stays sticky.
        let previous_upward = self.expanded_upward;
        if !self.expanded && !self.animating {
            upward = space_above > space_below;
            self.expanded_upward = upward;
        }
        let space = if upward { space_above } else { space_below };
        let target = desired.min(space.max(COLLAPSED_HEIGHT));
        // The window spans all the room on that side and only moves when the dock
        // has changed sides or displays; expanding itself never touches it.
        let envelope = space.max(COLLAPSED_HEIGHT);
        let current_height = f32::from(bounds.size.height);
        if upward != previous_upward || (current_height - envelope).abs() > 0.5 {
            let anchor = Bounds::new(
                point(px(f32::from(bounds.origin.x)), px(y)),
                size(px(self.logical_width), px(COLLAPSED_HEIGHT)),
            );
            chrome::set_window_rect(window, envelope_bounds(anchor, envelope, upward));
            self.logical_height = envelope;
        }
        self.expanded = true;
        self.layout_height = target;
        if self.active_plugin.is_none() {
            self.expanded_height = target;
        }
        self.start_reveal(target, cx);
        cx.notify();
    }

    fn collapse(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.expanded {
            return;
        }
        self.expanded = false;
        self.resize_drag = None;
        self.start_reveal(COLLAPSED_HEIGHT, cx);
        cx.notify();
    }

    /// Top edge of the collapsed dock (the mini header) for the current bounds.
    /// When expanded upward the header sits at the bottom of the window; when
    /// expanded downward (or collapsed) it sits at the top.
    fn collapsed_anchor_y(&self, bounds: Bounds<Pixels>) -> f32 {
        if self.expanded_upward {
            f32::from(bounds.origin.y) + f32::from(bounds.size.height) - COLLAPSED_HEIGHT
        } else {
            f32::from(bounds.origin.y)
        }
    }

    fn begin_resize(&mut self, start: Point<Pixels>) {
        if !self.expanded || self.reveal.is_some() {
            return;
        }
        self.resize_drag = Some(ResizeDrag {
            start,
            width: self.logical_width,
            height: self.visual_height,
        });
    }

    fn update_resize(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.resize_drag else { return };
        let dx = f32::from(position.x - drag.start.x);
        let mut dy = f32::from(position.y - drag.start.y);
        if self.expanded_upward {
            dy = -dy;
        }
        let room = f32::from(window.bounds().size.height).max(MIN_EXPANDED_HEIGHT);
        let width = (drag.width + dx).clamp(MIN_WIDTH, MAX_WIDTH);
        let height = (drag.height + dy).clamp(MIN_EXPANDED_HEIGHT, room);
        if width == self.logical_width && height == self.visual_height {
            return;
        }
        self.logical_width = width;
        if height != self.visual_height {
            self.layout_height = height;
            self.visual_height = height;
            // A dedicated plugin view is a different size from the full dock.
            if self.active_plugin.is_none() {
                self.expanded_height = height;
                self.expanded_height_manual = true;
                self.config
                    .borrow_mut()
                    .set(&["window", "manual_height"], Value::Bool(true));
            }
        }
        cx.notify();
    }

    fn end_resize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.resize_drag.take().is_some() {
            self.remember_geometry(window);
            self.save_config();
            cx.notify();
        }
    }

    fn toggle_expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded {
            self.collapse(window, cx);
        } else {
            self.active_plugin = None;
            self.expand(window, cx);
        }
    }

    fn click_pill(&mut self, plugin_id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // A pill always leaves Settings for that plugin, never toggles it shut.
        let left_settings = self.settings_panel.is_some();
        if left_settings {
            self.close_settings(cx);
        }
        let show_all = self
            .config
            .borrow()
            .get(&["app", "pill_action"])
            .and_then(Value::as_str)
            == Some("all");
        let target = (!show_all).then_some(plugin_id);
        if !left_settings && self.expanded && self.active_plugin == target {
            self.collapse(window, cx);
        } else {
            self.active_plugin = target;
            self.expand(window, cx);
        }
    }

    fn open_root_menu(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let mut items = vec![ContextMenuItem::action(
            if self.expanded { "Collapse" } else { "Expand" },
            MenuCommand::ToggleExpand,
        )];
        items.push(ContextMenuItem::separator());
        for plugin in &self.plugins {
            let label = if self.pill_enabled(plugin.id()) {
                format!("Hide {} pill", plugin.name())
            } else {
                format!("Show {} pill", plugin.name())
            };
            items.push(ContextMenuItem::action(
                label,
                MenuCommand::TogglePill(plugin.id()),
            ));
        }
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::action("Quit PyroDock", MenuCommand::Quit));
        self.open_menu_window(items, position, window, cx, false);
    }

    fn open_toggles_menu(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let mut items: Vec<ContextMenuItem> = self
            .plugins
            .iter()
            .map(|plugin| {
                let label = if self.pill_enabled(plugin.id()) {
                    format!("Hide {} pill", plugin.name())
                } else {
                    format!("Show {} pill", plugin.name())
                };
                ContextMenuItem::action(label, MenuCommand::TogglePill(plugin.id()))
            })
            .collect();
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::action("Quit PyroDock", MenuCommand::Quit));
        self.open_menu_window(items, position, window, cx, false);
    }

    fn open_plugin_menu(
        &mut self,
        plugin_id: &'static str,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let mut include_global = false;
        let mut consumed = false;
        if let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|plugin| plugin.id() == plugin_id)
        {
            consumed = plugin.on_pill_context(cx);
            include_global = plugin.menu_includes_global();
        }
        if consumed {
            return;
        }
        let entries: Vec<MenuEntry> = self
            .plugins
            .iter()
            .find(|plugin| plugin.id() == plugin_id)
            .map(|plugin| plugin.menu())
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        let mut items: Vec<ContextMenuItem> = entries
            .into_iter()
            .map(|entry| {
                if entry.separator {
                    ContextMenuItem::separator()
                } else {
                    ContextMenuItem {
                        label: entry.label,
                        command: entry
                            .action
                            .map(|action| MenuCommand::Plugin(plugin_id, action)),
                        separator: false,
                        disabled: entry.disabled,
                    }
                }
            })
            .collect();
        if include_global {
            items.push(ContextMenuItem::separator());
            items.push(ContextMenuItem::action("Quit PyroDock", MenuCommand::Quit));
        }
        self.open_menu_window(items, position, window, cx, false);
    }

    pub fn open_plugin_dropdown(
        &mut self,
        plugin_id: &'static str,
        key: &'static str,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let entries: Vec<MenuEntry> = self
            .plugins
            .iter()
            .find(|plugin| plugin.id() == plugin_id)
            .map(|plugin| plugin.dropdown(key))
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        let items = entries
            .into_iter()
            .map(|entry| {
                if entry.separator {
                    ContextMenuItem::separator()
                } else {
                    ContextMenuItem {
                        label: entry.label,
                        command: entry
                            .action
                            .map(|action| MenuCommand::Plugin(plugin_id, action)),
                        separator: false,
                        disabled: entry.disabled,
                    }
                }
            })
            .collect();
        self.open_menu_window(items, position, window, cx, true);
    }

    fn open_menu_window(
        &mut self,
        items: Vec<ContextMenuItem>,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
        searchable: bool,
    ) {
        if items.is_empty() {
            return;
        }
        let Some(dock_window) = self.dock_window else {
            return;
        };
        let width = if searchable { 280.0 } else { 220.0 };
        let screen_position = window.bounds().origin + position;
        let display = window.display(cx).or_else(|| cx.primary_display());
        let display_id = display.as_ref().map(|display| display.id());
        let area = display
            .as_ref()
            .map(|display| display.visible_bounds())
            .unwrap_or_else(|| Bounds::new(Point::default(), size(px(1280.), px(720.))));
        let height = (menu_height(&items) + if searchable { 30.0 } else { 0.0 })
            .min(260.0)
            .min((f32::from(area.size.height) - 16.0).max(60.0));
        let min_x = f32::from(area.origin.x);
        let min_y = f32::from(area.origin.y);
        let max_x = (min_x + f32::from(area.size.width) - width).max(min_x);
        let max_y = (min_y + f32::from(area.size.height) - height).max(min_y);
        let x = f32::from(screen_position.x).clamp(min_x, max_x);
        let y = f32::from(screen_position.y).clamp(min_y, max_y);

        self.menu_window_count += 1;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(x), px(y)),
                size(px(width), px(height)),
            ))),
            // Without this GPUI validates the bounds against the primary monitor and,
            // when the dock is on another display, falls back to a huge default window
            // on the first monitor instead of placing the menu next to the dock.
            display_id,
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let focus_handle = cx.focus_handle();
            window.focus(&focus_handle, cx);
            let search = searchable.then(|| widgets::new_input("Type to search", "", window, cx));
            cx.new(|cx| {
                let search_subscription = search.as_ref().map(|input| {
                    cx.subscribe_in(
                        input,
                        window,
                        |this: &mut MenuView, _, event: &InputEvent, window, cx| match event {
                            InputEvent::Change => cx.notify(),
                            InputEvent::PressEnter { .. } => this.activate_first(window, cx),
                            _ => {}
                        },
                    )
                });
                MenuView {
                    items,
                    search,
                    _search_subscription: search_subscription,
                    focus_handle,
                    search_focused: false,
                    dock_window,
                    activation_subscription: None,
                    has_been_active: false,
                    closed: false,
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn run_menu_command(
        &mut self,
        command: MenuCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suppress_clicks();
        match command {
            MenuCommand::Plugin(plugin_id, action) => {
                if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
                    plugin.perform(&action, cx);
                }
                self.save_config();
            }
            MenuCommand::TogglePill(plugin_id) => {
                let enabled = !self.pill_enabled(plugin_id);
                self.set_pill_enabled(plugin_id, enabled);
            }
            MenuCommand::ToggleExpand => {
                self.toggle_expand(window, cx);
            }
            MenuCommand::Quit => {
                self.save_config();
                self.dispose();
                cx.quit();
            }
            MenuCommand::ComboSelect(selected) => {
                if let Some(callback) = self.pending_combo_callback.take() {
                    callback(self, cx, selected);
                }
            }
        }
        cx.notify();
    }

    fn header_summary(&self) -> HeaderSummary {
        let mut summary = HeaderSummary::default();
        for plugin in &self.plugins {
            let header = plugin.header();
            if summary.subtext.is_empty() && !header.subtext.is_empty() {
                summary.subtext = header.subtext;
                summary.subtext_value = header.subtext_value;
                summary.subtext_control = header.subtext_control;
                summary.subtext_plugin = plugin.id();
            }
            if !header.currency.is_empty() {
                summary.currency = header.currency;
                summary.currency_value = header.currency_value;
            }
            if let Some(rates) = plugin.network_rates() {
                summary.network = Some(rates);
            }
            if let Some(temperature) = plugin.gpu_temperature() {
                summary.temperature = Some(temperature);
            }
        }
        summary
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let summary = self.header_summary();
        let expanded = self.expanded;

        let pill_bar = {
            let mut bar = div()
                .id("pill-bar")
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(24.))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_toggles_menu(event.position, window, cx);
                    }),
                );
            for plugin in &self.plugins {
                let id = plugin.id();
                let header = plugin.header();
                if !self.pill_enabled(id) || header.label.is_empty() {
                    continue;
                }
                let status = header.status.unwrap_or(Status::Muted);
                let label = header.label.clone();
                let pill = div()
                    .id(SharedString::from(format!("pill-{id}")))
                    .h(px(24.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(radius::PILL)
                    .bg(color::PILL_BG())
                    .border_1()
                    .border_color(color::PILL_BORDER())
                    .cursor_pointer()
                    .text_size(font::PILL_SIZE())
                    .font_weight(font::PILL_WEIGHT())
                    .font_family(font::PILL_FAMILY())
                    .text_color(color::TEXT_PRIMARY())
                    .hover(|style| {
                        style
                            .bg(color::PILL_BG_HOVER())
                            .border_color(color::PILL_BORDER_HOVER())
                    })
                    .child(
                        svg()
                            .path(icon_path("dot"))
                            .size(px(8.))
                            .text_color(status.color()),
                    )
                    .child(div().child(label))
                    .children(header.controls.iter().map(|control| {
                        let action = control.action;
                        div()
                            .id(SharedString::from(format!("pill-{id}-{action}")))
                            .size(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|style| style.bg(gpui::rgba(0xffffff2e)))
                            .tooltip({
                                let tip = SharedString::from(control.tooltip.clone());
                                move |_window, cx| {
                                    cx.new(|_| crate::widgets::TextTooltip(tip.clone())).into()
                                }
                            })
                            .child(
                                svg()
                                    .path(icon_path(control.icon))
                                    .size(px(12.))
                                    .text_color(control.color),
                            )
                            .on_mouse_down(MouseButton::Left, |_event, _window, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _event, _window, cx| {
                                cx.stop_propagation();
                                this.plugin_action(id, action, cx);
                            }))
                    }))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        cx.stop_propagation();
                        this.click_pill(id, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_plugin_menu(id, event.position, window, cx);
                        }),
                    );
                bar = bar.child(pill);
            }
            bar
        };

        let mut details = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(18.))
            .font_family(font::PILL_FAMILY())
            .font_weight(font::DETAIL_WEIGHT())
            .text_size(px(10.));
        if !summary.subtext.is_empty() {
            let value = summary.subtext_value.clone();
            let mut label = div()
                .id("header-subtext")
                .text_size(px(10.))
                .font_family(font::PILL_FAMILY())
                .font_weight(font::DETAIL_WEIGHT())
                .text_color(color::TEXT_SECONDARY())
                .child(summary.subtext.clone());
            if !value.is_empty() {
                label = label.cursor_pointer().on_click(cx.listener(
                    move |_this, _event, _window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    },
                ));
            }
            details = details.child(label);
            if let Some(control) = summary.subtext_control.clone() {
                let id = summary.subtext_plugin;
                let action = control.action;
                details = details.child(
                    div()
                        .id(SharedString::from(format!("subtext-{id}-{action}")))
                        .size(px(16.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|style| style.bg(gpui::rgba(0xffffff2e)))
                        .tooltip({
                            let tip = SharedString::from(control.tooltip.clone());
                            move |_window, cx| {
                                cx.new(|_| crate::widgets::TextTooltip(tip.clone())).into()
                            }
                        })
                        .child(
                            svg()
                                .path(icon_path(control.icon))
                                .size(px(12.))
                                .text_color(control.color),
                        )
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            cx.stop_propagation();
                            this.plugin_action(id, action, cx);
                        })),
                );
            }
        }
        if let Some(temperature) = &summary.temperature {
            details = details.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        svg()
                            .path(icon_path("thermometer"))
                            .size(px(11.))
                            .text_color(color::WARNING()),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_family(font::PILL_FAMILY())
                            .font_weight(font::DETAIL_WEIGHT())
                            .text_color(color::TEXT_SECONDARY())
                            .child(temperature.clone()),
                    ),
            );
        }
        if let Some((down, up)) = &summary.network {
            details = details.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        svg()
                            .path(icon_path("download"))
                            .size(px(11.))
                            .text_color(color::SUCCESS()),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_family(font::PILL_FAMILY())
                            .font_weight(font::DETAIL_WEIGHT())
                            .text_color(color::TEXT_SECONDARY())
                            .child(down.clone()),
                    ),
            );
            details = details.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        svg()
                            .path(icon_path("upload"))
                            .size(px(11.))
                            .text_color(color::ACCENT()),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_family(font::PILL_FAMILY())
                            .font_weight(font::DETAIL_WEIGHT())
                            .text_color(color::TEXT_SECONDARY())
                            .child(up.clone()),
                    ),
            );
        }
        if !summary.currency.is_empty() {
            let value = summary.currency_value.clone();
            let mut label = div()
                .id("header-currency")
                .text_size(px(10.))
                .font_family(font::PILL_FAMILY())
                .font_weight(font::DETAIL_WEIGHT())
                .text_color(color::TEXT_SECONDARY())
                .child(summary.currency.clone());
            if !value.is_empty() {
                label = label.cursor_pointer().on_click(cx.listener(
                    move |_this, _event, _window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    },
                ));
            }
            details = details.child(label);
        }

        let chevron = div()
            .id("chevron")
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::BTN)
            .bg(color::BTN_BG())
            .border_1()
            .border_color(color::ACTION_BORDER())
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(color::BTN_BG_HOVER())
                    .border_color(color::BTN_BORDER_HOVER())
            })
            .active(|style| style.bg(color::BTN_BG_PRESS()))
            .child(
                svg()
                    .path(icon_path(if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    }))
                    .size(px(14.))
                    .text_color(color::TEXT_SECONDARY()),
            )
            .on_click(cx.listener(|this, _event, window, cx| {
                cx.stop_propagation();
                this.toggle_expand(window, cx);
            }));

        let mut dots = div().flex().flex_col().gap(px(2.5));
        for _ in 0..3 {
            dots = dots.child(
                div()
                    .flex()
                    .gap(px(2.5))
                    .child(div().size(px(3.5)).rounded_full().bg(color::DOT()))
                    .child(div().size(px(3.5)).rounded_full().bg(color::DOT())),
            );
        }
        let grip = div()
            .id("drag-grip")
            .size(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(WindowControlArea::Drag)
            .cursor(CursorStyle::OpenHand)
            .child(dots);

        let center = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(pill_bar)
            .child(details);

        div()
            .id("header")
            .h(px(COLLAPSED_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(3.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_toggles_menu(event.position, window, cx);
                }),
            )
            .child(grip)
            .child(center)
            .child(chevron)
            .into_any_element()
    }

    fn render_tiles(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let active = self.active_plugin;
        let ids: Vec<&'static str> = self
            .plugins
            .iter()
            .filter(|plugin| {
                active.map_or_else(|| self.tile_enabled(plugin.id()), |id| plugin.id() == id)
            })
            .map(|plugin| plugin.id())
            .collect();
        let mut tiles = Vec::new();
        for id in ids {
            let Some(plugin) = self.plugins.iter().find(|plugin| plugin.id() == id) else {
                continue;
            };
            let title = plugin.tile_title();
            let subtitle = plugin.tile_subtitle();
            let status = plugin.tile_status();
            let actions = plugin.actions();
            let detail_height = plugin.detail_height();
            let detail = plugin.render_detail(cx);
            let mut row = div()
                .id(SharedString::from(format!("tile-row-{id}")))
                .flex()
                .items_center()
                .gap(px(8.))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    this.plugin_primary(id, cx);
                }))
                .child(icon_box(plugin.icon(), status.color()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(font::TITLE_SIZE())
                                .font_weight(font::TITLE_WEIGHT())
                                .text_color(color::TEXT_PRIMARY())
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(font::SUBTITLE_SIZE())
                                .text_color(color::TEXT_SECONDARY())
                                .child(subtitle),
                        ),
                );
            for action in actions {
                row = row.child(widgets::action_button(
                    cx,
                    id,
                    action.id,
                    action.icon,
                    action.tooltip,
                    action.enabled,
                ));
            }
            let mut card = widgets::tile_card()
                .id(SharedString::from(format!("tile-{id}")))
                .child(row);
            if detail_height > 0.0 {
                card = card.child(detail);
            }
            card = card.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_plugin_menu(id, event.position, window, cx);
                }),
            );
            tiles.push(card.into_any_element());
        }
        tiles
    }

    fn render_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let grip = div()
            .id("resize-grip")
            .cursor(if self.expanded_upward {
                CursorStyle::ResizeUpRightDownLeft
            } else {
                CursorStyle::ResizeUpLeftDownRight
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    this.begin_resize(event.position);
                }),
            )
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .path(icon_path(if self.expanded_upward {
                        "resize-up"
                    } else {
                        "resize"
                    }))
                    .size(px(14.))
                    .text_color(color::TEXT_SECONDARY()),
            );
        let settings = div()
            .id("dock-settings")
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::BTN)
            .cursor_pointer()
            .hover(|style| style.bg(color::BTN_BG_HOVER()))
            .active(|style| style.bg(color::BTN_BG_PRESS()))
            .child(
                svg()
                    .path(icon_path("settings"))
                    .size(px(14.))
                    .text_color(color::TEXT_SECONDARY()),
            )
            .on_click(cx.listener(|this, _event, window, cx| {
                cx.stop_propagation();
                if !this.expanded {
                    this.toggle_expand(window, cx);
                }
                if this.settings_panel.is_none() {
                    this.open_settings(window, cx);
                }
            }));

        div()
            .h(px(FOOTER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .justify_between()
            .items_center()
            .px(px(5.))
            .pb(px(2.))
            .child(settings)
            .child(grip)
            .into_any_element()
    }

    pub fn begin_slider_drag(
        &mut self,
        plugin_id: &'static str,
        control: &'static str,
        bounds: Bounds<Pixels>,
        value: i32,
        cx: &mut Context<Self>,
    ) {
        let value = value.clamp(0, 100);
        self.slider_drag = Some(SliderDrag {
            plugin_id,
            control,
            bounds,
            value,
        });
        self.preview_slider(plugin_id, control, value, cx);
    }

    pub fn update_slider_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.slider_drag.as_mut() else {
            return;
        };
        let width = f32::from(drag.bounds.size.width);
        if width <= 0.0 {
            return;
        }
        let fraction = (f32::from(position.x - drag.bounds.origin.x) / width).clamp(0.0, 1.0);
        let value = (fraction * 100.0).round() as i32;
        if value == drag.value {
            return;
        }
        drag.value = value;
        let (plugin_id, control, value) = (drag.plugin_id, drag.control, drag.value);
        self.preview_slider(plugin_id, control, value, cx);
    }

    pub fn end_slider_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.slider_drag.take() else {
            return;
        };
        let action = format!("set_{}:{}", drag.control, drag.value);
        if let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|plugin| plugin.id() == drag.plugin_id)
        {
            plugin.perform(&action, cx);
        }
        cx.notify();
    }

    fn preview_slider(
        &mut self,
        plugin_id: &'static str,
        control: &'static str,
        value: i32,
        cx: &mut Context<Self>,
    ) {
        let action = format!("preview_{control}:{value}");
        if let Some(plugin) = self
            .plugins
            .iter_mut()
            .find(|plugin| plugin.id() == plugin_id)
        {
            plugin.perform(&action, cx);
        }
        cx.notify();
    }
}

/// Lower is a better hit: the label starts with the query, then the query is
/// the leading initials of its words, then the query occurs anywhere inside.
fn menu_search_rank(label: &str, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(2);
    }
    let label = label.to_lowercase();
    if label.starts_with(query) {
        return Some(0);
    }
    let initials: String = label
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .filter_map(|word| word.chars().next())
        .collect();
    if initials.starts_with(query) {
        return Some(1);
    }
    if label.contains(query) { Some(2) } else { None }
}

fn ranked_menu_items(items: &[ContextMenuItem], query: &str) -> Vec<usize> {
    let mut ranked: Vec<(u8, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| {
            if item.separator {
                return None;
            }
            menu_search_rank(&item.label, query).map(|rank| (rank, index))
        })
        .collect();
    if !query.is_empty() {
        ranked.sort_by_key(|(rank, index)| (*rank, *index));
    }
    ranked.into_iter().map(|(_, index)| index).collect()
}

fn menu_height(items: &[ContextMenuItem]) -> f32 {
    items
        .iter()
        .map(|item| if item.separator { 9.0 } else { 26.0 })
        .sum::<f32>()
        + 8.0
}

struct MenuView {
    items: Vec<ContextMenuItem>,
    search: Option<gpui::Entity<InputState>>,
    _search_subscription: Option<Subscription>,
    focus_handle: FocusHandle,
    search_focused: bool,
    dock_window: WindowHandle<DockView>,
    activation_subscription: Option<Subscription>,
    has_been_active: bool,
    closed: bool,
}

impl MenuView {
    fn remove_after_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = window.window_handle().downcast::<MenuView>() else {
            window.remove_window();
            return;
        };
        chrome::hide_window(window);
        cx.spawn(async move |_this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = handle.update(cx, |_view, window, _cx| {
                window.remove_window();
            });
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.closed = true;
        let dock_window = self.dock_window;
        let _ = dock_window.update(cx, |dock, _dock_window, cx| {
            dock.menu_window_count = dock.menu_window_count.saturating_sub(1);
            cx.notify();
        });
        self.remove_after_hide(window, cx);
    }

    fn query(&self, cx: &App) -> String {
        self.search
            .as_ref()
            .map(|input| input.read(cx).value().to_lowercase())
            .unwrap_or_default()
    }

    fn activate_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let command = ranked_menu_items(&self.items, &self.query(cx))
            .into_iter()
            .find_map(|index| {
                let item = &self.items[index];
                (!item.disabled).then(|| item.command.clone()).flatten()
            });
        if let Some(command) = command {
            self.activate(command, window, cx);
        }
    }

    fn activate(&mut self, command: MenuCommand, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.closed = true;
        let dock_window = self.dock_window;
        let quitting = matches!(command, MenuCommand::Quit);
        let _ = dock_window.update(cx, |dock, dock_window, cx| {
            dock.menu_window_count = dock.menu_window_count.saturating_sub(1);
            dock.run_menu_command(command, dock_window, cx);
        });
        self.remove_after_hide(window, cx);
        if !quitting {
            let _ = dock_window.update(cx, |_dock, dock_window, _cx| {
                dock_window.activate_window();
            });
        }
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activation_subscription.is_none() {
            self.activation_subscription =
                Some(cx.observe_window_activation(window, |this, window, cx| {
                    if window.is_window_active() {
                        this.has_been_active = true;
                    } else if this.has_been_active {
                        this.close(window, cx);
                    }
                }));
        }
        if let Some(search) = self.search.clone().filter(|_| !self.search_focused) {
            self.search_focused = true;
            // The focus node is registered while this frame paints, so focusing
            // now is a no-op. Defer until the searchable menu can receive keys.
            cx.on_next_frame(window, move |this, window, cx| {
                if !this.closed {
                    search.update(cx, |input, cx| input.focus(window, cx));
                }
            });
        }

        let query = self.query(cx);
        let mut panel = div()
            .id("menu-scroll")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(radius::MENU)
            .bg(color::MENU_BG())
            .border_1()
            .border_color(color::MENU_BORDER())
            .shadow_lg()
            .font_family(font::FAMILY())
            .text_color(color::TEXT_PRIMARY())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.close(window, cx)));
        if let Some(search) = &self.search {
            panel = panel.child(div().px(px(4.)).pb(px(2.)).child(widgets::text_field(search)));
        }
        let visible: Vec<usize> = if !query.is_empty() {
            ranked_menu_items(&self.items, &query)
        } else {
            (0..self.items.len()).collect()
        };
        for index in visible {
            let item = &self.items[index];
            if item.separator {
                panel = panel.child(
                    div()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(4.))
                        .bg(color::MENU_SEPARATOR()),
                );
                continue;
            }
            let mut row = div()
                .id(SharedString::from(format!("menu-item-{index}")))
                .h(px(26.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(radius::MENUITEM)
                .text_size(font::MENU_SIZE())
                .text_color(if item.disabled {
                    color::TEXT_MUTED()
                } else {
                    color::TEXT_PRIMARY()
                })
                .child(item.label.clone());
            if !item.disabled {
                if let Some(command) = item.command.clone() {
                    let right_click_command = command.clone();
                    row = row
                        .cursor_pointer()
                        .hover(|style| style.bg(color::MENU_ITEM_SELECTED()))
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            cx.stop_propagation();
                            this.activate(command.clone(), window, cx);
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.activate(right_click_command.clone(), window, cx);
                            }),
                        );
                }
            }
            panel = panel.child(row);
        }
        panel
    }
}

#[derive(Default)]
struct HeaderSummary {
    subtext: String,
    subtext_value: String,
    subtext_control: Option<crate::plugin::PillControl>,
    subtext_plugin: &'static str,
    currency: String,
    currency_value: String,
    network: Option<(String, String)>,
    temperature: Option<String>,
}

impl Render for DockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_initial_expand {
            self.pending_initial_expand = false;
            self.expand(window, cx);
        }
        self.advance_reveal(window);
        for plugin in self.plugins.iter_mut() {
            plugin.sync_inputs(window, cx);
        }
        let topmost = self.config.borrow().get_bool(&["app", "always_on_top"]) == Some(true);
        if self.window_ready && self.topmost != Some(topmost) {
            chrome::set_topmost(window, topmost);
            self.topmost = Some(topmost);
        }
        let upward = self.expanded_upward;
        let visual_height = self.visual_height.max(COLLAPSED_HEIGHT);
        let width = self.logical_width;
        let scale = window.scale_factor();
        let visible_w = (width * scale).round() as i32;
        let visible_h = (visual_height * scale).round() as i32;
        let radius_px = f32::from(theme::radius::ROOT) * scale;
        if let Some(apply) = chrome::region_update(
            window,
            visible_w,
            visible_h,
            upward,
            radius_px.round() as i32,
        ) {
            cx.spawn(async move |_, _| apply()).detach();
        }
        {
            let cfg = self.config.borrow();
            let backdrop_name = cfg
                .get(&["app", "backdrop"])
                .and_then(|v| v.as_str())
                .unwrap_or("mica")
                .to_string();
            let theme_name = cfg
                .get(&["app", "theme"])
                .and_then(|v| v.as_str())
                .unwrap_or("dark")
                .to_string();
            drop(cfg);
            chrome::set_backdrop(window, &backdrop_name, theme_name != "light");
            if let Some(target) = chrome::window_target(window) {
                let total_h = (f32::from(window.bounds().size.height) * scale).round();
                let top = if upward {
                    (total_h - visible_h as f32).max(0.0)
                } else {
                    0.0
                };
                crate::glass::update(
                    target.hwnd(),
                    crate::glass::GlassBackdrop::from_config(&backdrop_name),
                    theme_name != "light",
                    [0.0, top, visible_w as f32, visible_h as f32],
                    radius_px,
                );
            }
        }
        let header = self.render_header(cx);
        let mut root_bg = color::ROOT_BG();
        {
            let cfg = self.config.borrow();
            let backdrop_name = cfg
                .get(&["app", "backdrop"])
                .and_then(|v| v.as_str())
                .unwrap_or("mica");
            let opacity_val = cfg
                .get(&["app", "opacity"])
                .and_then(|v| v.as_f64())
                .unwrap_or(0.86);
            root_bg.a = match backdrop_name.to_ascii_lowercase().as_str() {
                "none" => 0.0,
                "solid" => opacity_val.clamp(0.2, 1.0),
                _ => self.glass_root_alpha(opacity_val),
            } as f32;
            theme::override_root_bg_alpha(root_bg.a);
        }
        let mut panel = div()
            .id("dock-panel")
            .absolute()
            .left_0()
            .w(px(width))
            .h(px(visual_height))
            .flex()
            .flex_col()
            .rounded(radius::ROOT)
            .bg(root_bg)
            .overflow_hidden()
            .font_family(font::FAMILY())
            .text_color(color::TEXT_PRIMARY())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_root_menu(event.position, window, cx);
                }),
            );
        panel = if upward {
            // Keep the header on screen while the panel is shorter than its content.
            panel.bottom_0().justify_end()
        } else {
            panel.top_0()
        };

        if self.shows_content() {
            let tiles = self.render_tiles(cx);
            let content: AnyElement = if self.settings_panel.is_some() {
                render_settings_panel(self, Rc::clone(&self.config), cx)
            } else {
                div().children(tiles).into_any_element()
            };
            let mut scroll = div()
                .id("content-scroll")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(TILE_GAP))
                .px(px(6.))
                .overflow_y_scroll()
                .child(content);
            scroll = if upward {
                scroll.pt(px(6.)).pb(px(0.))
            } else {
                scroll.pt(px(0.)).pb(px(6.))
            };
            let footer = self.render_footer(cx);
            if upward {
                panel = panel.child(footer).child(scroll).child(header);
            } else {
                panel = panel.child(header).child(scroll).child(footer);
            }
        } else {
            panel = panel.child(header);
        }

        // Registered on the window so the drag keeps tracking outside the dock.
        let weak = cx.weak_entity();
        let resize_tracker = gpui::canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let moved = weak.clone();
                window.on_mouse_event(move |event: &gpui::MouseMoveEvent, _, window, cx| {
                    moved
                        .update(cx, |this, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                this.update_resize(event.position, window, cx);
                            } else {
                                this.end_resize(window, cx);
                            }
                        })
                        .ok();
                });
                window.on_mouse_event(move |_: &gpui::MouseUpEvent, _, window, cx| {
                    weak.update(cx, |this, cx| this.end_resize(window, cx)).ok();
                });
            },
        )
        .absolute()
        .size(px(0.));
        div()
            .id("dock-root")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(panel)
            .child(resize_tracker)
    }
}
