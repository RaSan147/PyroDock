use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, DisplayId, MouseButton,
    MouseDownEvent, Pixels, Point, SharedString, Subscription, TaskExt, Window,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowHandle, WindowKind,
    WindowOptions, div, point, px, size, svg,
};
use serde_json::Value;

use crate::chrome;
use crate::config::Config;
use crate::icons::icon_path;
use crate::plugin::{MenuEntry, Plugin, Status};
use crate::theme::{color, font, radius};
use crate::widgets::{self, icon_box};

pub const COLLAPSED_HEIGHT: f32 = 50.0;
const TILE_GAP: f32 = 5.0;
const MIN_EXPANDED_HEIGHT: f32 = 130.0;
const MIN_WIDTH: f32 = 320.0;
const DEFAULT_WIDTH: f32 = 440.0;
const MAX_WIDTH: f32 = 680.0;
const FOOTER_HEIGHT: f32 = 32.0;
const TILE_BASE_HEIGHT: f32 = 54.0;
const ANIMATION_TICK: Duration = Duration::from_millis(8);
const ANIMATION_MIN_MS: f32 = 140.0;
const ANIMATION_MAX_MS: f32 = 240.0;

#[derive(Clone)]
enum MenuCommand {
    Plugin(&'static str, String),
    TogglePill(&'static str),
    ToggleExpand,
    Quit,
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

pub struct DockView {
    config: Rc<RefCell<Config>>,
    plugins: Vec<Box<dyn Plugin>>,
    expanded: bool,
    expanded_upward: bool,
    expanded_height: f32,
    expanded_height_manual: bool,
    pending_height: Option<f32>,
    active_plugin: Option<&'static str>,
    dock_window: Option<WindowHandle<DockView>>,
    menu_window_count: usize,
    slider_drag: Option<SliderDrag>,
    subscriptions: Vec<Subscription>,
    pending_initial_expand: bool,
    hotkey_queue: Arc<Mutex<Vec<i32>>>,
    /// Set while the expand/collapse geometry animation is running.
    animating: bool,
    /// Incremented whenever a new animation starts so stale animation tasks stop.
    animation_generation: u64,
    /// Scale factor last seen for this window, used to detect monitor DPI changes.
    last_scale_factor: f32,
    /// Logical width the dock should keep when it is moved between monitors.
    logical_width: f32,
}

pub fn restore_geometry(
    config: &Config,
    cx: &App,
) -> (Bounds<Pixels>, f32, Option<DisplayId>) {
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

    let saved = config.get(&["window", "geometry"]).and_then(Value::as_array);
    let Some(saved) = saved.filter(|array| array.len() == 4) else {
        return (default_bounds, 0.0, primary_id);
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
                display
                    .uuid()
                    .ok()
                    .map(|uuid| uuid.to_string())
                    .as_deref()
                    == Some(wanted)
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
        Bounds::new(
            point(px(x), px(y)),
            size(px(width), px(COLLAPSED_HEIGHT)),
        ),
        expanded_height,
        Some(display.id()),
    )
}

impl DockView {
    pub fn new(
        cx: &mut Context<Self>,
        config: Rc<RefCell<Config>>,
        plugins: Vec<Box<dyn Plugin>>,
        expanded_height: f32,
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
                    if !chrome::is_native_resizing() {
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
                        plugin.perform(if direction > 0 { "scale_up" } else { "scale_down" }, cx);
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

        let expanded_height_manual = config
            .borrow()
            .get_bool(&["window", "manual_height"])
            .unwrap_or(false);

        Self {
            config,
            plugins,
            expanded: false,
            expanded_upward: false,
            expanded_height,
            expanded_height_manual,
            pending_height: None,
            active_plugin: None,
            dock_window: None,
            menu_window_count: 0,
            slider_drag: None,
            subscriptions: Vec::new(),
            pending_initial_expand: false,
            hotkey_queue,
            animating: false,
            animation_generation: 0,
            last_scale_factor: 1.0,
            logical_width: DEFAULT_WIDTH,
        }
    }

    pub fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        chrome::configure_window(window);
        chrome::set_rounded_region(window, f32::from(radius::ROOT));
        self.dock_window = window.window_handle().downcast::<DockView>();
        chrome::set_resize_state(false, self.expanded_upward);
        self.last_scale_factor = window.scale_factor();
        self.logical_width = f32::from(window.bounds().size.width);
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

        let start_expanded = self
            .config
            .borrow()
            .get_bool(&["window", "expanded"])
            .unwrap_or(false);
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
        if let Some(plugin) = self.plugins.iter_mut().find(|p| p.id() == plugin_id) {
            plugin.perform(action, cx);
        }
        self.save_config();
        cx.notify();
    }

    fn on_window_bounds_changed(&mut self, window: &mut Window, cx: &App) {
        // The animation drives the window rect itself; ignore intermediate bounds.
        if self.animating {
            return;
        }
        chrome::set_rounded_region(window, f32::from(radius::ROOT));
        let bounds = window.bounds();
        let scale = window.scale_factor();
        if (scale - self.last_scale_factor).abs() > 0.001 {
            self.last_scale_factor = scale;
            // Windows may keep the physical size across a DPI change, which turns into a
            // bigger logical size on the lower-DPI monitor. Re-apply our intended logical
            // size instead of remembering that inflated geometry.
            let current_width = f32::from(bounds.size.width);
            let current_height = f32::from(bounds.size.height);
            let target_width = self.logical_width;
            let target_height = if self.expanded {
                self.expanded_height.max(MIN_EXPANDED_HEIGHT)
            } else {
                COLLAPSED_HEIGHT
            };
            if (current_width - target_width).abs() > 0.5
                || (current_height - target_height).abs() > 0.5
            {
                let x = f32::from(bounds.origin.x);
                let y = f32::from(bounds.origin.y);
                let target_y = if self.expanded && self.expanded_upward {
                    y + current_height - target_height
                } else {
                    y
                };
                let target = Bounds::new(
                    point(px(x), px(target_y)),
                    size(px(target_width), px(target_height)),
                );
                self.pending_height = Some(target_height);
                chrome::set_window_rect(window, target);
                self.remember_geometry_bounds(target);
                return;
            }
        }
        let x = f32::from(bounds.origin.x);
        let y = f32::from(bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        self.logical_width = width;

        if let Some(expected) = self.pending_height {
            if (height - expected).abs() <= 1.0 {
                self.pending_height = None;
            } else {
                return;
            }
        }

        if self.expanded {
            if height < MIN_EXPANDED_HEIGHT - 0.5 {
                let target_height = MIN_EXPANDED_HEIGHT;
                let target_y = if self.expanded_upward {
                    y + height - target_height
                } else {
                    y
                };
                self.pending_height = Some(target_height);
                chrome::set_window_rect(
                    window,
                    Bounds::new(
                        point(px(x), px(target_y)),
                        size(px(width), px(target_height)),
                    ),
                );
                return;
            }
            if (height - self.expanded_height).abs() > 0.5 {
                self.expanded_height = height;
                if !self.expanded_height_manual {
                    self.expanded_height_manual = true;
                    self.config.borrow_mut().set(
                        &["window", "manual_height"],
                        Value::Bool(true),
                    );
                }
            }
        } else if height > COLLAPSED_HEIGHT + 0.5 {
            let target_y = if self.expanded_upward {
                y + height - COLLAPSED_HEIGHT
            } else {
                y
            };
            self.pending_height = Some(COLLAPSED_HEIGHT);
            chrome::set_window_rect(
                window,
                Bounds::new(
                    point(px(x), px(target_y)),
                    size(px(width), px(COLLAPSED_HEIGHT)),
                ),
            );
            return;
        }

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
        // Always persist the collapsed header position as the anchor, even while the
        // window is expanded upward, so a restart re-opens the header where the user left it.
        let anchor_y = if self.expanded_upward && self.shows_content() {
            y_raw + height_raw - COLLAPSED_HEIGHT
        } else {
            y_raw
        };
        let y = f64::from(anchor_y);
        let width = f64::from(f32::from(bounds.size.width));
        let height = f64::from(if self.expanded_height > 0.0 {
            self.expanded_height
        } else {
            f32::from(bounds.size.height)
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

    fn animate_window_to(
        &mut self,
        window: &mut Window,
        from: Bounds<Pixels>,
        to: Bounds<Pixels>,
        final_height: f32,
        cx: &mut Context<Self>,
    ) {
        self.animation_generation = self.animation_generation.wrapping_add(1);
        let generation = self.animation_generation;
        if cx.reduce_motion() {
            self.animating = false;
            self.pending_height = Some(final_height);
            chrome::set_window_rect(window, to);
            self.remember_geometry_bounds(to);
            return;
        }
        self.animating = true;
        let Some(handle) = self.dock_window else {
            self.animating = false;
            return;
        };
        let distance = (f32::from(to.origin.y) - f32::from(from.origin.y)).abs()
            + (f32::from(to.size.height) - f32::from(from.size.height)).abs();
        let duration_ms =
            (ANIMATION_MIN_MS + distance * 0.22).clamp(ANIMATION_MIN_MS, ANIMATION_MAX_MS);
        let started = std::time::Instant::now();
        cx.spawn(async move |_this, cx| {
            loop {
                cx.background_executor().timer(ANIMATION_TICK).await;
                let progress =
                    (started.elapsed().as_secs_f32() * 1000.0 / duration_ms).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - progress).powi(3);
                let lerp = |a: f32, b: f32| a + (b - a) * eased;
                let frame = Bounds::new(
                    point(
                        px(lerp(f32::from(from.origin.x), f32::from(to.origin.x))),
                        px(lerp(f32::from(from.origin.y), f32::from(to.origin.y))),
                    ),
                    size(
                        px(lerp(f32::from(from.size.width), f32::from(to.size.width))),
                        px(lerp(f32::from(from.size.height), f32::from(to.size.height))),
                    ),
                );
                let done = progress >= 1.0;
                let updated = handle.update(cx, |dock, window, cx| {
                    if dock.animation_generation != generation {
                        return false;
                    }
                    if done {
                        chrome::set_window_rect(window, to);
                        chrome::set_rounded_region(window, f32::from(radius::ROOT));
                        dock.animating = false;
                        dock.pending_height = Some(final_height);
                        dock.logical_width = f32::from(to.size.width);
                        dock.remember_geometry_bounds(to);
                        cx.notify();
                        return false;
                    }
                    chrome::set_window_rect(window, frame);
                    chrome::set_rounded_region(window, f32::from(radius::ROOT));
                    cx.notify();
                    true
                });
                if !matches!(updated, Ok(true)) || done {
                    break;
                }
            }
        })
        .detach();
    }

    fn save_config(&mut self) {
        {
            let mut config = self.config.borrow_mut();
            config.set(
                &["window", "expanded"],
                Value::Bool(self.expanded),
            );
            let _ = config.save();
        }
    }

    fn dispose(&mut self) {
        for plugin in self.plugins.iter_mut() {
            plugin.dispose();
        }
    }

    fn pill_enabled(&self, plugin_id: &str) -> bool {
        self.config
            .borrow()
            .get_bool(&["window", "pills", plugin_id])
            .unwrap_or(false)
    }

    fn set_pill_enabled(&mut self, plugin_id: &str, enabled: bool) {
        self.config.borrow_mut().set(
            &["window", "pills", plugin_id],
            Value::Bool(enabled),
        );
        self.save_config();
    }

    fn tile_height(plugin: &dyn Plugin) -> f32 {
        TILE_BASE_HEIGHT + plugin.detail_height()
    }

    fn content_height_for(&self, active: Option<&'static str>) -> f32 {
        let mut total = 0.0;
        let mut count = 0;
        for plugin in &self.plugins {
            if let Some(id) = active {
                if plugin.id() != id {
                    continue;
                }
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
        let x = f32::from(bounds.origin.x);
        let y = f32::from(bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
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
        let space_below = area_bottom - y;
        let space_above = (y + height) - area_top;
        let (upward, target, target_y) = if space_below < desired && space_above > space_below {
            let target = desired.min(space_above.max(COLLAPSED_HEIGHT));
            (true, target, (y + height) - target)
        } else {
            let target = desired.min(space_below.max(COLLAPSED_HEIGHT));
            (false, target, y)
        };
        self.expanded = true;
        self.expanded_upward = upward;
        self.expanded_height = target;
        chrome::set_resize_state(true, upward);
        self.pending_height = Some(target);
        let target_bounds = Bounds::new(
            point(px(x), px(target_y)),
            size(px(width), px(target)),
        );
        self.animate_window_to(window, bounds, target_bounds, target, cx);
        cx.notify();
    }

    fn collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.expanded {
            return;
        }
        let bounds = window.bounds();
        let x = f32::from(bounds.origin.x);
        let y = f32::from(bounds.origin.y);
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        let target_y = if self.expanded_upward {
            y + height - COLLAPSED_HEIGHT
        } else {
            y
        };
        self.expanded = false;
        chrome::set_resize_state(false, self.expanded_upward);
        self.pending_height = Some(COLLAPSED_HEIGHT);
        let target_bounds = Bounds::new(
            point(px(x), px(target_y)),
            size(px(width), px(COLLAPSED_HEIGHT)),
        );
        self.animate_window_to(window, bounds, target_bounds, COLLAPSED_HEIGHT, cx);
        cx.notify();
    }

    fn toggle_expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.expanded {
            self.collapse(window, cx);
        } else {
            self.active_plugin = None;
            self.expand(window, cx);
        }
    }

    fn click_pill(
        &mut self,
        plugin_id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.expanded && self.active_plugin == Some(plugin_id) {
            self.collapse(window, cx);
        } else {
            self.active_plugin = Some(plugin_id);
            self.expand(window, cx);
        }
    }

    fn open_root_menu(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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
        self.open_menu_window(items, position, window, cx);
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
                ContextMenuItem::action(
                    label,
                    MenuCommand::TogglePill(plugin.id()),
                )
            })
            .collect();
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::action("Quit PyroDock", MenuCommand::Quit));
        self.open_menu_window(items, position, window, cx);
    }

    fn open_plugin_menu(
        &mut self,
        plugin_id: &'static str,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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
        items.push(ContextMenuItem::separator());
        items.push(ContextMenuItem::action("Quit PyroDock", MenuCommand::Quit));
        self.open_menu_window(items, position, window, cx);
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
        self.open_menu_window(items, position, window, cx);
    }

    fn open_menu_window(
        &mut self,
        items: Vec<ContextMenuItem>,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        let Some(dock_window) = self.dock_window else {
            return;
        };
        let width = 220.0_f32;
        let screen_position = window.bounds().origin + position;
        let display = window.display(cx).or_else(|| cx.primary_display());
        let display_id = display.as_ref().map(|display| display.id());
        let area = display
            .as_ref()
            .map(|display| display.visible_bounds())
            .unwrap_or_else(|| {
                Bounds::new(Point::default(), size(px(1280.), px(720.)))
            });
        let height = menu_height(&items)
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
        cx.open_window(options, move |_, cx| {
            cx.new(|_| MenuView {
                items,
                dock_window,
                activation_subscription: None,
                has_been_active: false,
                closed: false,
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
        }
        cx.notify();
    }

    pub fn plugin_key_input(
        &mut self,
        plugin_id: &'static str,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        if let Some(plugin) = self.plugins.iter_mut().find(|plugin| plugin.id() == plugin_id) {
            plugin.text_input(event, cx);
        }
        self.save_config();
        cx.notify();
    }

    fn header_summary(&self) -> HeaderSummary {
        let mut summary = HeaderSummary::default();
        for plugin in &self.plugins {
            let header = plugin.header();
            if summary.subtext.is_empty() && !header.subtext.is_empty() {
                summary.subtext = header.subtext;
                summary.subtext_value = header.subtext_value;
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
                    .bg(color::PILL_BG)
                    .border_1()
                    .border_color(color::PILL_BORDER)
                    .cursor_pointer()
                    .text_size(font::PILL_SIZE)
                    .font_weight(font::PILL_WEIGHT)
                    .font_family(font::PILL_FAMILY)
                    .text_color(color::TEXT_PRIMARY)
                    .hover(|style| {
                        style
                            .bg(color::PILL_BG_HOVER)
                            .border_color(color::PILL_BORDER_HOVER)
                    })
                    .child(
                        svg()
                            .path(icon_path("dot"))
                            .size(px(8.))
                            .text_color(status.color()),
                    )
                    .child(div().child(label))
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

        let mut details = div().flex().items_center().gap(px(8.)).h(px(18.));
        if !summary.subtext.is_empty() {
            let value = summary.subtext_value.clone();
            let mut label = div()
                .id("header-subtext")
                .text_size(px(10.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color::TEXT_SECONDARY)
                .child(summary.subtext.clone());
            if !value.is_empty() {
                label = label.cursor_pointer().on_click(cx.listener(
                    move |_this, _event, _window, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    },
                ));
            }
            details = details.child(label);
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
                            .text_color(color::WARNING),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color::TEXT_SECONDARY)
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
                            .text_color(color::SUCCESS),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color::TEXT_SECONDARY)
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
                            .text_color(color::ACCENT),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color::TEXT_SECONDARY)
                            .child(up.clone()),
                    ),
            );
        }
        if !summary.currency.is_empty() {
            let value = summary.currency_value.clone();
            let mut label = div()
                .id("header-currency")
                .text_size(px(10.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(color::TEXT_SECONDARY)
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
            .bg(color::BTN_BG)
            .border_1()
            .border_color(color::ACTION_BORDER)
            .cursor_pointer()
            .hover(|style| style.bg(color::BTN_BG_HOVER).border_color(color::BTN_BORDER_HOVER))
            .active(|style| style.bg(color::BTN_BG_PRESS))
            .child(
                svg()
                    .path(icon_path(if expanded {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    }))
                    .size(px(14.))
                    .text_color(color::TEXT_SECONDARY),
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
                    .child(div().size(px(3.5)).rounded_full().bg(color::DOT))
                    .child(div().size(px(3.5)).rounded_full().bg(color::DOT)),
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
            .filter(|plugin| active.is_none_or(|id| plugin.id() == id))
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
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon_box(plugin.icon(), status.color()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(font::TITLE_SIZE)
                                .font_weight(font::TITLE_WEIGHT)
                                .text_color(color::TEXT_PRIMARY)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(font::SUBTITLE_SIZE)
                                .text_color(color::TEXT_SECONDARY)
                                .child(subtitle),
                        ),
                );
            for action in actions {
                row = row.child(widgets::action_button(
                    cx,
                    id,
                    action.id,
                    action.icon,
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
                    .text_color(color::TEXT_SECONDARY),
            );
        let settings = div()
            .id("dock-settings")
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::BTN)
            .cursor_pointer()
            .hover(|style| style.bg(color::BTN_BG_HOVER))
            .active(|style| style.bg(color::BTN_BG_PRESS))
            .child(
                svg()
                    .path(icon_path("settings"))
                    .size(px(14.))
                    .text_color(color::TEXT_SECONDARY),
            )
            .on_click(cx.listener(|this, _event, window, cx| {
                cx.stop_propagation();
                let height = f32::from(window.bounds().size.height);
                let menu_height = (this.plugins.len() as f32 * 26.0 + 43.0).min(260.0);
                let y = if this.expanded_upward {
                    FOOTER_HEIGHT + 2.0
                } else {
                    (height - 36.0 - menu_height).max(8.0)
                };
                this.open_toggles_menu(
                    point(px(8.), px(y)),
                    window,
                    cx,
                );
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
        let fraction =
            (f32::from(position.x - drag.bounds.origin.x) / width).clamp(0.0, 1.0);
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

fn menu_height(items: &[ContextMenuItem]) -> f32 {
    items
        .iter()
        .map(|item| if item.separator { 9.0 } else { 26.0 })
        .sum::<f32>()
        + 8.0
}

struct MenuView {
    items: Vec<ContextMenuItem>,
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
            self.activation_subscription = Some(cx.observe_window_activation(
                window,
                |this, window, cx| {
                    if window.is_window_active() {
                        this.has_been_active = true;
                    } else if this.has_been_active {
                        this.close(window, cx);
                    }
                },
            ));
        }

        let mut panel = div()
            .id("menu-scroll")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(radius::MENU)
            .bg(color::MENU_BG)
            .border_1()
            .border_color(color::MENU_BORDER)
            .shadow_lg()
            .font_family(font::FAMILY)
            .text_color(color::TEXT_PRIMARY);
        for (index, item) in self.items.iter().enumerate() {
            if item.separator {
                panel = panel.child(
                    div()
                        .h(px(1.))
                        .mx(px(8.))
                        .my(px(4.))
                        .bg(color::MENU_SEPARATOR),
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
                .text_size(font::MENU_SIZE)
                .text_color(if item.disabled {
                    color::TEXT_MUTED
                } else {
                    color::TEXT_PRIMARY
                })
                .child(item.label.clone());
            if !item.disabled {
                if let Some(command) = item.command.clone() {
                    let right_click_command = command.clone();
                    row = row
                        .cursor_pointer()
                        .hover(|style| style.bg(color::MENU_ITEM_SELECTED))
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            cx.stop_propagation();
                            this.activate(command.clone(), window, cx);
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(
                                move |this, _event: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.activate(right_click_command.clone(), window, cx);
                                },
                            ),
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
    currency: String,
    currency_value: String,
    network: Option<(String, String)>,
    temperature: Option<String>,
}

impl Render for DockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.pending_initial_expand {
            self.pending_initial_expand = false;
            self.expand(_window, cx);
        }
        let header = self.render_header(cx);
        let mut root = div()
            .id("dock-root")
            .size_full()
            .flex()
            .flex_col()
            .rounded(radius::ROOT)
            .bg(color::ROOT_BG)
            .overflow_hidden()
            .font_family(font::FAMILY)
            .text_color(color::TEXT_PRIMARY)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.open_root_menu(event.position, window, cx);
                }),
            )
            ;

        if self.shows_content() {
            let tiles = self.render_tiles(cx);
            let upward = self.expanded_upward;
            if upward {
                // Pin the stack to the bottom edge so the header stays anchored while the
                // window is still shorter than header + footer during an upward animation.
                root = root.justify_end();
            }
            let mut scroll = div()
                .id("tiles-scroll")
                .flex_1()
                .min_h(px(0.))
                .flex()
                .flex_col()
                .gap(px(TILE_GAP))
                .px(px(6.))
                .overflow_y_scroll()
                .children(tiles);
            scroll = if upward {
                scroll.pt(px(6.)).pb(px(0.))
            } else {
                scroll.pt(px(0.)).pb(px(6.))
            };
            let footer = self.render_footer(cx);
            if upward {
                root = root.child(footer).child(scroll).child(header);
            } else {
                root = root.child(header).child(scroll).child(footer);
            }
        } else {
            root = root.child(header);
        }

        root
    }
}
