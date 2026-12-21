use std::rc::Rc;
use std::cell::RefCell;

use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, InteractiveElement, SharedString, div, px, svg};
use serde_json::Value;

use crate::config::Config;
use crate::plugin::{Plugin, SettingField, SettingKind};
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

pub struct SettingsPanelState {
    pub tab: SettingsTab,
    pub search: String,
    pub selected_plugin: Option<usize>,
    pub showing: bool,
    pub editing_field: Option<(String, String)>,
}

impl SettingsPanelState {
    pub fn new() -> Self {
        Self {
            tab: SettingsTab::General,
            search: String::new(),
            selected_plugin: None,
            showing: false,
            editing_field: None,
        }
    }
}

pub fn render_settings_panel(
    state: &mut SettingsPanelState,
    config: Rc<RefCell<Config>>,
    plugins: &[Box<dyn Plugin>],
    cx: &mut Context<DockView>,
) -> AnyElement {
    let query = state.search.to_lowercase();

    let header = div()
        .id("settings-header")
        .h(px(50.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .pt(px(4.))
        .pb(px(3.))
        .child(
            div()
                .id("settings-back-btn")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::BTN)
                .bg(color::BTN_BG())
                .border_1()
                .border_color(color::ACTION_BORDER())
                .cursor_pointer()
                .hover(|style| style.bg(color::BTN_BG_HOVER()))
                .child(
                    svg()
                        .path(crate::icons::icon_path("chevron-left"))
                        .size(px(14.))
                        .text_color(color::TEXT_SECONDARY()),
                )
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.close_settings(cx);
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .text_size(font::TITLE_SIZE())
                        .font_weight(font::TITLE_WEIGHT())
                        .text_color(color::TEXT_PRIMARY())
                        .child("Settings")
                )
                .child(
                    div()
                        .text_size(font::SUBTITLE_SIZE())
                        .text_color(color::TEXT_SECONDARY())
                        .child("Appearance, plugins, and behavior")
                ),
        );

    let search_row = div()
        .h(px(34.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            svg()
                .path(crate::icons::icon_path("search"))
                .size(px(13.))
                .text_color(color::TEXT_MUTED()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(widgets::text_field(
                    cx,
                    "__settings__",
                    "",
                    "settings-search",
                    &widgets::TextInput::new(
                        cx.focus_handle(),
                        "Search settings…",
                        widgets::InputMode::Text,
                    )
                    .with_text(state.search.clone())
                ))
                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _window, cx| {
                    if let Some(state) = this.settings_panel.as_mut() {
                        let key = event.keystroke.key.as_str();
                        match key {
                            "backspace" => {
                                if !state.search.is_empty() {
                                    state.search.pop();
                                }
                            }
                            _ => {
                                if let Some(ch) = event.keystroke.key_char.as_deref() {
                                    if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                                        state.search.push_str(ch);
                                    }
                                }
                            }
                        }
                        cx.notify();
                    }
                })),
        );

    let tabs = div()
        .h(px(34.))
        .px(px(12.))
        .flex()
        .gap(px(6.))
        .children(
            [
                SettingsTab::General,
                SettingsTab::Appearance,
                SettingsTab::Plugins,
            ]
            .into_iter()
            .map(|tab| {
                let active = state.tab == tab;
                let tab_idx = match tab {
                    SettingsTab::General => 0usize,
                    SettingsTab::Appearance => 1usize,
                    SettingsTab::Plugins => 2usize,
                };
                let mut btn = div()
                    .id(("settings-tab", tab_idx))
                    .h(px(26.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::BTN)
                    .text_size(font::MENU_SIZE())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if active {
                        color::TEXT_PRIMARY()
                    } else {
                        color::TEXT_SECONDARY()
                    })
                    .child(tab.label());
                if active {
                    btn = btn
                        .bg(color::TILE_BG_HOVER())
                        .border_1()
                        .border_color(color::ACTION_BORDER());
                } else {
                    btn = btn.hover(|style| style.bg(color::BTN_BG_HOVER()));
                }
                let tab_clone = tab;
                btn = btn.on_click(cx.listener(move |this, _event, _window, cx| {
                    if let Some(state) = this.settings_panel.as_mut() {
                        state.tab = tab_clone;
                        cx.notify();
                    }
                }));
                btn.into_any_element()
            }),
        );

    let content = match state.tab {
        SettingsTab::General => render_general(state, config.clone(), cx),
        SettingsTab::Appearance => render_appearance(state, config.clone(), cx),
        SettingsTab::Plugins => render_plugins(state, config.clone(), plugins, cx, &query),
    };

    div()
        .id("settings-panel")
        .flex()
        .flex_col()
        .w_full()
        .h_full()
        .bg(color::ROOT_BG())
        .font_family(font::FAMILY())
        .text_color(color::TEXT_PRIMARY())
        .child(header)
        .child(search_row)
        .child(tabs)
        .child(
            div()
                .id("settings-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .px(px(12.))
                .py(px(8.))
                .child(content),
        )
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
    state: &mut SettingsPanelState,
    config: Rc<RefCell<Config>>,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let _ = state;
    let config_ref = config.borrow();
    let animations = read_app_value(&config_ref, "app.animations").as_bool().unwrap_or(true);
    let always_on_top = read_app_value(&config_ref, "app.always_on_top").as_bool().unwrap_or(true);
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
            "Keep the dock above other windows.",
            always_on_top,
            move |this, cx, enabled| {
                let mut c = c2.borrow_mut();
                c.set(&["app", "always_on_top"], serde_json::Value::Bool(enabled));
                drop(c);
                this.set_always_on_top(enabled, cx);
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
    state: &mut SettingsPanelState,
    config: Rc<RefCell<Config>>,
    cx: &mut Context<DockView>,
) -> AnyElement {
    let _ = state;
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
    state: &mut SettingsPanelState,
    config: Rc<RefCell<Config>>,
    plugins: &[Box<dyn Plugin>],
    cx: &mut Context<DockView>,
    query: &str,
) -> AnyElement {
    let editing = state.editing_field.clone();
    let query_lower = query.trim().to_lowercase();
    let config_ref = config.borrow();
    let mut sections: Vec<AnyElement> = Vec::new();
    for plugin in plugins.iter() {
        let fields = plugin.settings_fields();
        if fields.is_empty() {
            continue;
        }
        let plugin_id = plugin.id();
        let plugin_name = plugin.name();
        let plugin_icon = plugin.icon();
        let plugin_matches = query_lower.is_empty()
            || plugin_name.to_lowercase().contains(&query_lower)
            || plugin_id.to_lowercase().contains(&query_lower);
        let filtered_fields: Vec<&SettingField> = fields
            .iter()
            .filter(|f| {
                plugin_matches
                    || f.label.to_lowercase().contains(&query_lower)
                    || f.description.to_lowercase().contains(&query_lower)
            })
            .collect();
        if filtered_fields.is_empty() {
            continue;
        }
        let c = config.clone();
        let section = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(8.))
            .py(px(6.))
            .rounded(radius::TILE)
            .bg(color::TILE_BG())
            .border_1()
            .border_color(color::TILE_BORDER())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        svg()
                            .path(crate::icons::icon_path(plugin_icon))
                            .size(px(14.))
                            .text_color(color::ACCENT()),
                    )
                    .child(
                        div()
                            .text_size(font::MENU_SIZE())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(color::TEXT_PRIMARY())
                            .child(plugin_name),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(
                        filtered_fields
                            .into_iter()
                            .map(|field| {
                                let pc = c.clone();
                                render_plugin_setting_row(
                                    cx,
                                    plugin_id,
                                    field,
                                    &config_ref,
                                    editing.as_ref(),
                                    move |this, cx, values| {
                                        let mut config = pc.borrow_mut();
                                        for (k, v) in &values {
                                            config.set_scoped(plugin_id, k, v.clone());
                                        }
                                        drop(config);
                                        this.save_config();
                                        cx.notify();
                                    },
                                )
                            })
                        )
                    );
        sections.push(section.into_any_element());
    }
    drop(config_ref);
    if sections.is_empty() {
        return div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(font::MENU_SIZE())
                    .text_color(color::TEXT_MUTED())
                    .child("No per-plugin settings available."),
            )
            .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(sections)
        .into_any_element()
}

fn render_plugin_setting_row<F>(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    field: &SettingField,
    config: &Config,
    editing: Option<&(String, String)>,
    on_change: F,
) -> AnyElement
where
    F: Fn(&mut DockView, &mut Context<DockView>, Vec<(&str, Value)>) + 'static,
{
    let current = config
        .get_scoped(plugin_id, field.key)
        .cloned()
        .unwrap_or(field.default.clone());
    let current_str = match &current {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let checked = matches!(&current, Value::Bool(true));
    let field_placeholder_owned = field.placeholder.to_string();
    let on_change = Rc::new(on_change);

    let field_key = field.key;
    match field.kind {
        SettingKind::Toggle => setting_row_toggle(
            cx,
            field_key,
            field.label,
            field.description,
            checked,
            move |this, cx, enabled| {
                let on_change = Rc::clone(&on_change);
                on_change(this, cx, vec![(field_key, Value::Bool(enabled))]);
            },
        ),
        SettingKind::Combo => {
            let choices = field.choices.clone();
            let current_val = current_str.clone();
            setting_row_combo(
                cx,
                field_key,
                field.label,
                field.description,
                plugin_id,
                &current_val,
                choices,
                move |this, cx, selected| {
                    let on_change = Rc::clone(&on_change);
                    on_change(this, cx, vec![(field_key, Value::String(selected))]);
                },
            )
        }
        SettingKind::Text | SettingKind::Int | SettingKind::Float | SettingKind::Opacity => {
            let placeholder = if field_placeholder_owned.is_empty() {
                field.default.to_string()
            } else {
                field_placeholder_owned
            };
            let edit_id = format!("{plugin_id}.{field_key}");
            let is_editing = editing.map(|(k, _)| k.as_str()) == Some(edit_id.as_str());
            let draft = if is_editing {
                editing
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| current_str.clone())
            } else {
                current_str.clone()
            };
            let display = if draft.is_empty() {
                placeholder.clone()
            } else if is_editing {
                format!("{draft}|")
            } else {
                draft.clone()
            };
            let kind = field.kind;
            let edit_id_click = edit_id.clone();
            let initial_draft = current_str.clone();
            let edit_id_key = edit_id.clone();
            let on_change_key = Rc::clone(&on_change);
            let focus = cx.focus_handle();
            let focus_click = focus.clone();
            let input_box = div()
                .id(SharedString::from(format!("setting-input-{edit_id}")))
                .track_focus(&focus)
                .min_w(px(72.))
                .max_w(px(150.))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(radius::BTN)
                .bg(color::BTN_BG())
                .border_1()
                .border_color(if is_editing {
                    color::ACCENT()
                } else {
                    color::ACTION_BORDER()
                })
                .cursor_text()
                .text_size(px(10.))
                .text_color(if draft.is_empty() && !is_editing {
                    color::TEXT_MUTED()
                } else {
                    color::TEXT_PRIMARY()
                })
                .child(display)
                .on_click(cx.listener(move |this, _event, window, cx| {
                    cx.stop_propagation();
                    focus_click.focus(window, cx);
                    if let Some(st) = this.settings_panel.as_mut() {
                        if st.editing_field.as_ref().map(|(k, _)| k.as_str())
                            != Some(edit_id_click.as_str())
                        {
                            st.editing_field =
                                Some((edit_id_click.clone(), initial_draft.clone()));
                        }
                        cx.notify();
                    }
                }))
                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _window, cx| {
                    let Some(st) = this.settings_panel.as_mut() else {
                        return;
                    };
                    if st.editing_field.as_ref().map(|(k, _)| k.as_str())
                        != Some(edit_id_key.as_str())
                    {
                        return;
                    }
                    let key = event.keystroke.key.as_str();
                    let mut commit_val: Option<Value> = None;
                    let mut cancel = false;
                    if let Some((_, buf)) = st.editing_field.as_mut() {
                        match key {
                            "escape" => {
                                cancel = true;
                            }
                            "enter" => {
                                commit_val = Some(parse_setting_value(kind, buf));
                            }
                            "backspace" => {
                                buf.pop();
                                commit_val = Some(parse_setting_value(kind, buf));
                            }
                            _ => {
                                if let Some(ch) = event.keystroke.key_char.as_deref() {
                                    for c in ch.chars() {
                                        let allowed = match kind {
                                            SettingKind::Int => {
                                                c.is_ascii_digit() || (c == '-' && buf.is_empty())
                                            }
                                            SettingKind::Float | SettingKind::Opacity => {
                                                c.is_ascii_digit()
                                                    || (c == '.' && !buf.contains('.'))
                                                    || (c == '-' && buf.is_empty())
                                            }
                                            _ => !c.is_control(),
                                        };
                                        if allowed {
                                            buf.push(c);
                                        }
                                    }
                                    commit_val = Some(parse_setting_value(kind, buf));
                                }
                            }
                        }
                    }
                    if cancel {
                        st.editing_field = None;
                        cx.notify();
                        return;
                    }
                    if key == "enter" {
                        st.editing_field = None;
                    }
                    if let Some(val) = commit_val {
                        on_change_key(this, cx, vec![(field_key, val)]);
                    }
                    cx.notify();
                }));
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
                                .child(field.label),
                        )
                        .child(if field.description.is_empty() {
                            div().into_any_element()
                        } else {
                            div()
                                .text_size(px(10.))
                                .text_color(color::TEXT_MUTED())
                                .child(field.description)
                                .into_any_element()
                        }),
                )
                .child(input_box)
                .into_any_element()
        }
    }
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

fn parse_setting_value(kind: SettingKind, raw: &str) -> Value {
    match kind {
        SettingKind::Int => raw
            .trim()
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(raw.to_string())),
        SettingKind::Float | SettingKind::Opacity => raw
            .trim()
            .parse::<f64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(raw.to_string())),
        _ => Value::String(raw.to_string()),
    }
}

fn white_rgba() -> gpui::Rgba {
    gpui::Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    }
}
