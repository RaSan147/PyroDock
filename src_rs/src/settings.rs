use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, InteractiveElement, SharedString, Subscription,
    Window, div, px, svg,
};
use gpui_component::input::{InputEvent, InputState};
use serde_json::Value;

use crate::config::Config;
use crate::plugin::{Plugin, SettingKind};
use crate::theme::{self, color, font, radius, ACCENT_CHOICES, BACKDROP_CHOICES, THEME_CHOICES};
use crate::widgets;
use crate::window::DockView;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Plugins,
}

impl SettingsTab {
    fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Plugins => "Plugins",
        }
    }
}

struct Field {
    plugin_id: &'static str,
    key: &'static str,
    input: Entity<InputState>,
}

pub struct SettingsPanelState {
    tab: SettingsTab,
    search: Entity<InputState>,
    /// Created once per visit so focus, caret and undo history survive repaints.
    fields: Vec<Field>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPanelState {
    pub fn new(
        plugins: &[Box<dyn Plugin>],
        config: &Config,
        window: &mut Window,
        cx: &mut Context<DockView>,
    ) -> Self {
        let search = widgets::new_input("Search plugins…", "", window, cx);
        let mut subscriptions = vec![cx.subscribe_in(
            &search,
            window,
            |this: &mut DockView, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(panel) = this.settings_panel.as_mut() {
                        panel.tab = SettingsTab::Plugins;
                    }
                    cx.notify();
                }
            },
        )];
        let mut fields = Vec::new();
        for plugin in plugins {
            let plugin_id = plugin.id();
            for field in plugin.settings_fields() {
                if !matches!(field.kind, SettingKind::Text | SettingKind::Int) {
                    continue;
                }
                let key = field.key;
                let value = match config.get_scoped(plugin_id, key).unwrap_or(&field.default) {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                let input = widgets::new_input(field.placeholder, value, window, cx);
                if key == "password" {
                    input.update(cx, |input, cx| input.set_masked(true, window, cx));
                }
                subscriptions.push(cx.subscribe_in(
                    &input,
                    window,
                    move |this: &mut DockView, input, event: &InputEvent, _window, cx| {
                        if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                            let text = input.read(cx).value().to_string();
                            this.apply_plugin_setting(plugin_id, key, &text, cx);
                        }
                    },
                ));
                fields.push(Field {
                    plugin_id,
                    key,
                    input,
                });
            }
        }
        Self {
            tab: SettingsTab::General,
            search,
            fields,
            _subscriptions: subscriptions,
        }
    }

    pub fn field_keys(&self) -> Vec<(&'static str, &'static str)> {
        self.fields.iter().map(|f| (f.plugin_id, f.key)).collect()
    }

    fn field(&self, plugin_id: &str, key: &str) -> Option<&Entity<InputState>> {
        self.fields
            .iter()
            .find(|f| f.plugin_id == plugin_id && f.key == key)
            .map(|f| &f.input)
    }

    pub fn field_text(&self, plugin_id: &str, key: &str, cx: &gpui::App) -> Option<String> {
        self.field(plugin_id, key)
            .map(|input| input.read(cx).value().to_string())
    }
}

pub fn render_settings_panel(
    dock: &DockView,
    config: Rc<RefCell<Config>>,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let Some(state) = dock.settings_panel.as_ref() else {
        return div().into_any_element();
    };
    let query = state.search.read(cx).value().trim().to_lowercase();

    let header = div()
        .id("settings-header")
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(2.))
        .py(px(4.))
        .child(icon_button(cx, "settings-back-btn", "chevron-left", true, |this, cx| {
            this.close_settings(cx);
        }))
        .child(
            div()
                .flex_1()
                .text_size(font::TITLE_SIZE())
                .font_weight(font::TITLE_WEIGHT())
                .child("Settings"),
        )
        .child(widgets::text_field(&state.search).w(px(190.)));

    let tabs = div().flex().gap(px(6.)).pb(px(6.)).children(
        [
            SettingsTab::General,
            SettingsTab::Appearance,
            SettingsTab::Plugins,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, tab)| {
            let active = state.tab == tab;
            div()
                .id(("settings-tab", index))
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(radius::BTN)
                .cursor_pointer()
                .text_size(font::MENU_SIZE())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(if active {
                    color::TEXT_PRIMARY()
                } else {
                    color::TEXT_SECONDARY()
                })
                .when(active, |tab| {
                    tab.bg(color::TILE_BG_HOVER())
                        .border_1()
                        .border_color(color::ACTION_BORDER())
                })
                .when(!active, |tab| tab.hover(|s| s.bg(color::BTN_BG_HOVER())))
                .child(tab.label())
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    if let Some(state) = this.settings_panel.as_mut() {
                        state.tab = tab;
                        cx.notify();
                    }
                }))
        }),
    );

    let content = match state.tab {
        SettingsTab::General => render_general(config, cx),
        SettingsTab::Appearance => render_appearance(config, cx),
        SettingsTab::Plugins => render_plugins(dock, state, &query, cx),
    };

    // The dock's content area already scrolls, so this is a plain column.
    div()
        .id("settings-panel")
        .flex()
        .flex_col()
        .w_full()
        .child(header)
        .child(tabs)
        .child(content)
        .into_any_element()
}

fn read_app_value(config: &Config, config_key: &str) -> serde_json::Value {
    let parts: Vec<&str> = config_key.split('.').collect();
    config
        .get(&parts)
        .cloned()
        .unwrap_or(serde_json::Value::Null)
}

fn render_general(
    config: Rc<RefCell<Config>>,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let config_ref = config.borrow();
    let animations = read_app_value(&config_ref, "app.animations").as_bool().unwrap_or(true);
    let always_on_top = read_app_value(&config_ref, "app.always_on_top").as_bool().unwrap_or(false);
    let pill_action = read_app_value(&config_ref, "app.pill_action")
        .as_str()
        .unwrap_or("plugin")
        .to_string();
    let start_expanded = read_app_value(&config_ref, "app.start_expanded").as_bool().unwrap_or(false);
    drop(config_ref);

    let c1 = config.clone();
    let c2 = config.clone();
    let c3 = config.clone();
    let c4 = config.clone();
    let rows: Vec<AnyElement> = vec![
        setting_row_toggle(
            cx,
            "animations",
            "Animated transitions",
            "Animate expand, collapse, and resize.",
            animations,
            move |this, cx, enabled| {
                let mut c = c1.borrow_mut();
                c.set(&["app", "animations"], serde_json::Value::Bool(enabled));
                drop(c);
                this.set_animations_enabled(enabled, cx);
                this.save_config();
                cx.notify();
            },
        ),
        setting_row_toggle(
            cx,
            "always_on_top",
            "Always on top",
            "Keep the dock above other windows, including fullscreen apps.",
            always_on_top,
            move |this, cx, enabled| {
                let mut c = c2.borrow_mut();
                c.set(&["app", "always_on_top"], serde_json::Value::Bool(enabled));
                drop(c);
                this.save_config();
                cx.notify();
            },
        ),
        setting_row_combo(
            cx,
            "pill_action",
            "Pill click action",
            "What clicking a plugin pill does.",
            "app.pill_action",
            &pill_action,
            vec![("plugin", "Show that plugin"), ("all", "Show all tiles")],
            move |this, cx, selected| {
                let mut c = c3.borrow_mut();
                c.set(&["app", "pill_action"], serde_json::Value::String(selected.clone()));
                drop(c);
                this.save_config();
                cx.notify();
            },
        ),
        setting_row_toggle(
            cx,
            "start_expanded",
            "Start expanded",
            "Open the dock expanded on startup.",
            start_expanded,
            move |this, cx, enabled| {
                let mut c = c4.borrow_mut();
                c.set(&["app", "start_expanded"], serde_json::Value::Bool(enabled));
                drop(c);
                this.save_config();
                cx.notify();
            },
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(rows)
        .into_any_element()
}

fn render_appearance(
    config: Rc<RefCell<Config>>,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let config_ref = config.borrow();
    let theme = read_app_value(&config_ref, "app.theme")
        .as_str()
        .unwrap_or("dark")
        .to_string();
    let backdrop = read_app_value(&config_ref, "app.backdrop")
        .as_str()
        .unwrap_or("mica")
        .to_string();
    let accent = read_app_value(&config_ref, "app.accent")
        .as_str()
        .unwrap_or("blue")
        .to_string();
    let opacity = read_app_value(&config_ref, "app.opacity")
        .as_f64()
        .unwrap_or(0.86);
    drop(config_ref);

    let c1 = config.clone();
    let c2 = config.clone();
    let c3 = config.clone();
    let c4 = config.clone();
    let theme_choices: Vec<(&'static str, &'static str)> =
        THEME_CHOICES.iter().map(|(k, v)| (*k, *v)).collect();
    let backdrop_choices: Vec<(&'static str, &'static str)> =
        BACKDROP_CHOICES.iter().map(|(k, v)| (*k, *v)).collect();
    let accent_choices: Vec<(&'static str, &'static str)> =
        ACCENT_CHOICES.iter().map(|(k, v, _)| (*k, *v)).collect();
    let opacity_choices: Vec<(&'static str, &'static str)> = vec![
        ("0.35", "35%"),
        ("0.50", "50%"),
        ("0.70", "70%"),
        ("0.86", "86%"),
        ("1.00", "100%"),
    ];

    let rows: Vec<AnyElement> = vec![
        setting_row_combo(
            cx,
            "theme",
            "Theme",
            "Color scheme for the dock.",
            "app.theme",
            &theme,
            theme_choices,
            move |this, cx, selected| {
                let mut c = c1.borrow_mut();
                c.set(&["app", "theme"], serde_json::Value::String(selected.clone()));
                let accent_val = c
                    .get(&["app", "accent"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("blue")
                    .to_string();
                drop(c);
                theme::set_config_overrides(
                    theme::theme_colors(&selected),
                    Default::default(),
                    Default::default(),
                );
                this.apply_theme(Some(&selected), Some(&accent_val), None, None, cx);
            },
        ),
        setting_row_combo(
            cx,
            "backdrop",
            "Backdrop",
            "Window background style (glass effects).",
            "app.backdrop",
            &backdrop,
            backdrop_choices,
            move |this, cx, selected| {
                let mut c = c2.borrow_mut();
                c.set(&["app", "backdrop"], serde_json::Value::String(selected.clone()));
                let theme_val = c
                    .get(&["app", "theme"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("dark")
                    .to_string();
                let opacity_val = c
                    .get(&["app", "opacity"])
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.86);
                let animations = c
                    .get(&["app", "animations"])
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                drop(c);
                this.apply_theme(Some(&theme_val), None, Some(opacity_val), Some(&selected), cx);
                this.set_animations_enabled(animations, cx);
            },
        ),
        setting_row_combo(
            cx,
            "accent",
            "Accent color",
            "Primary accent used by controls and charts.",
            "app.accent",
            &accent,
            accent_choices,
            move |this, cx, selected| {
                let mut c = c3.borrow_mut();
                c.set(&["app", "accent"], serde_json::Value::String(selected.clone()));
                let theme_val = c
                    .get(&["app", "theme"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("dark")
                    .to_string();
                drop(c);
                theme::set_config_overrides(
                    theme::theme_colors(&theme_val),
                    Default::default(),
                    Default::default(),
                );
                this.apply_theme(Some(&theme_val), Some(&selected), None, None, cx);
            },
        ),
        setting_row_combo(
            cx,
            "opacity",
            "Dock opacity",
            "Transparency of the dock backdrop.",
            "app.opacity",
            &format!("{:.2}", opacity),
            opacity_choices,
            move |this, cx, selected| {
                let opacity_val: f64 = selected.parse().unwrap_or(0.86);
                let mut c = c4.borrow_mut();
                c.set(&["app", "opacity"], serde_json::Value::from(opacity_val));
                let theme_val = c
                    .get(&["app", "theme"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("dark")
                    .to_string();
                let backdrop_val = c
                    .get(&["app", "backdrop"])
                    .and_then(|v| v.as_str())
                    .unwrap_or("mica")
                    .to_string();
                let animations = c
                    .get(&["app", "animations"])
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                drop(c);
                this.apply_theme(Some(&theme_val), None, Some(opacity_val), Some(&backdrop_val), cx);
                this.set_animations_enabled(animations, cx);
            },
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(rows)
        .into_any_element()
}

fn render_plugins(
    dock: &DockView,
    state: &SettingsPanelState,
    query: &str,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let count = dock.plugins.len();
    let mut cards = Vec::new();
    for (index, plugin) in dock.plugins.iter().enumerate() {
        let id = plugin.id();
        let fields = plugin.settings_fields();
        let matches = query.is_empty()
            || plugin.name().to_lowercase().contains(query)
            || fields.iter().any(|f| f.label.to_lowercase().contains(query));
        if !matches {
            continue;
        }
        let tile = dock.tile_enabled(id);
        let pill = dock.pill_enabled(id);
        let title = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                svg()
                    .path(crate::icons::icon_path(plugin.icon()))
                    .size(px(14.))
                    .text_color(color::ACCENT()),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(font::MENU_SIZE())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(plugin.name()),
            )
            .child(chip(cx, format!("tile-{id}"), "Tile", tile, move |this, cx| {
                this.set_tile_enabled(id, !tile, cx);
            }))
            .child(chip(cx, format!("pill-{id}"), "Pill", pill, move |this, cx| {
                this.set_pill_enabled(id, !pill);
                cx.notify();
            }))
            .child(icon_button(
                cx,
                format!("up-{id}"),
                "chevron-up",
                index > 0,
                move |this, cx| this.move_plugin(id, false, cx),
            ))
            .child(icon_button(
                cx,
                format!("down-{id}"),
                "chevron-down",
                index + 1 < count,
                move |this, cx| this.move_plugin(id, true, cx),
            ));
        let options = fields.into_iter().filter_map(|field| {
            let input = state.field(id, field.key)?;
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .text_size(px(10.5))
                            .text_color(color::TEXT_SECONDARY())
                            .child(field.label),
                    )
                    .child(widgets::text_field(input).w(px(190.))),
            )
        });
        cards.push(widgets::tile_card().gap(px(6.)).child(title).children(options));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(10.))
                .text_color(color::TEXT_MUTED())
                .child("Choose what appears in the dock and in which order."),
        )
        .children(cards)
        .into_any_element()
}

/// Small on/off button.
fn chip(
    cx: &mut Context<DockView>,
    id: String,
    label: &'static str,
    on: bool,
    on_click: impl Fn(&mut DockView, &mut Context<DockView>) + 'static,
) -> AnyElement {
    div()
        .id(SharedString::from(id))
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(radius::BTN)
        .border_1()
        .border_color(if on { color::ACCENT() } else { color::ACTION_BORDER() })
        .bg(color::BTN_BG())
        .cursor_pointer()
        .text_size(px(10.))
        .text_color(if on { color::TEXT_PRIMARY() } else { color::TEXT_MUTED() })
        .child(label)
        .on_click(cx.listener(move |this, _event, _window, cx| on_click(this, cx)))
        .into_any_element()
}

fn icon_button(
    cx: &mut Context<DockView>,
    id: impl Into<SharedString>,
    icon: &'static str,
    enabled: bool,
    on_click: impl Fn(&mut DockView, &mut Context<DockView>) + 'static,
) -> AnyElement {
    div()
        .id(id.into())
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG())
        .border_1()
        .border_color(color::ACTION_BORDER())
        .child(
            svg()
                .path(crate::icons::icon_path(icon))
                .size(px(12.))
                .text_color(color::TEXT_SECONDARY()),
        )
        .when(!enabled, |button| button.opacity(0.35))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|s| s.bg(color::BTN_BG_HOVER()))
                .on_click(cx.listener(move |this, _event, _window, cx| on_click(this, cx)))
        })
        .into_any_element()
}

fn setting_row_toggle<F>(
    cx: &mut Context<DockView>,
    key: &'static str,
    label: &'static str,
    description: &'static str,
    checked: bool,
    on_change: F,
) -> AnyElement
where
    F: Fn(&mut DockView, &mut Context<DockView>, bool) + 'static,
{
    let key_owned = key.to_string();
    let on_change = Box::new(on_change);
    let mut toggle = div()
        .id(SharedString::from(format!("setting-toggle-{key_owned}")))
        .w(px(36.))
        .h(px(20.))
        .px(px(2.))
        .flex()
        .items_center()
        .justify_start()
        .rounded(px(10.))
        .bg(if checked { color::ACCENT() } else { color::BTN_BG() })
        .border_1()
        .border_color(if checked { color::ACCENT() } else { color::ACTION_BORDER() })
        .cursor_pointer()
        .child(
            div()
                .size(px(14.))
                .rounded_full()
                .bg(white_rgba())
                .ml(if checked { px(16.) } else { px(0.) }),
        );
    toggle = toggle.on_click(cx.listener(move |this, _event, _window, cx| {
        let new_value = !checked;
        on_change(this, cx, new_value);
    }));
    let label_owned = label.to_string();
    let desc_owned = description.to_string();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radius::BTN)
        .bg(color::TILE_BG())
        .border_1()
        .border_color(color::TILE_BORDER())
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(color::TEXT_PRIMARY())
                        .child(label_owned),
                )
                .child(if desc_owned.is_empty() {
                    div().into_any_element()
                } else {
                    div()
                        .text_size(px(10.))
                        .text_color(color::TEXT_MUTED())
                        .child(desc_owned)
                        .into_any_element()
                }),
        )
        .child(toggle)
        .into_any_element()
}

fn setting_row_combo<F>(
    cx: &mut Context<DockView>,
    key: &'static str,
    label: &'static str,
    description: &'static str,
    config_key: &str,
    current: &str,
    choices: Vec<(&'static str, &'static str)>,
    on_select: F,
) -> AnyElement
where
    F: Fn(&mut DockView, &mut Context<DockView>, String) + 'static,
{
    let _key_owned = key.to_string();
    let choices_owned = choices.clone();
    let current_owned = current.to_string();
    let on_select = Rc::new(on_select);
    let display = choices
        .iter()
        .find(|(k, _)| *k == current)
        .map(|(_, label)| *label)
        .unwrap_or(current)
        .to_string();
    let mut btn = div()
        .id(gpui::SharedString::from(format!(
            "settings-combo-{config_key}-{key}"
        )))
        .h(px(24.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .rounded(radius::BTN)
        .bg(color::BTN_BG())
        .border_1()
        .border_color(color::ACTION_BORDER())
        .cursor_pointer()
        .hover(|s| s.bg(color::BTN_BG_HOVER()).border_color(color::BTN_BORDER_HOVER()))
        .child(
            div()
                .text_size(px(10.))
                .text_color(color::TEXT_SECONDARY())
                .child(display),
        )
        .child(
            svg()
                .path(crate::icons::icon_path("chevron-down"))
                .size(px(10.))
                .text_color(color::TEXT_MUTED()),
        );
    btn = btn.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
        cx.stop_propagation();
        let position = event.position();
        let choices_clone = choices_owned.clone();
        let current_clone = current_owned.clone();
        let on_select_clone = Rc::clone(&on_select);
        this.open_setting_combo(
            "",
            key,
            choices_clone,
            &current_clone,
            position,
            window,
            cx,
            move |_dock, _cx, selected| {
                on_select_clone(_dock, _cx, selected);
            },
        );
    }));
    let label_owned = label.to_string();
    let desc_owned = description.to_string();
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radius::BTN)
        .bg(color::TILE_BG())
        .border_1()
        .border_color(color::TILE_BORDER())
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(color::TEXT_PRIMARY())
                        .child(label_owned),
                )
                .child(if desc_owned.is_empty() {
                    div().into_any_element()
                } else {
                    div()
                        .text_size(px(10.))
                        .text_color(color::TEXT_MUTED())
                        .child(desc_owned)
                        .into_any_element()
                }),
        )
        .child(btn)
        .into_any_element()
}

fn white_rgba() -> gpui::Rgba {
    gpui::Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    }
}
