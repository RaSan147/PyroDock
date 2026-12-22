use crate::theme::color;
use crate::window::DockView;
use gpui::{AnyElement, Context, Entity, Rgba, Window};
use gpui_component::input::{InputEvent, InputState};
use serde_json::Value;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Status {
    Muted,
    Success,
    Warning,
    Danger,
}

impl Status {
    pub fn color(self) -> Rgba {
        match self {
            Status::Muted => color::TEXT_MUTED(),
            Status::Success => color::SUCCESS(),
            Status::Warning => color::WARNING(),
            Status::Danger => color::DANGER(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub label: String,
    pub status: Option<Status>,
    pub subtext: String,
    pub subtext_value: String,
    /// Tiny clickable icon drawn right after the subtext (e.g. show/hide).
    pub subtext_control: Option<PillControl>,
    pub currency: String,
    pub currency_value: String,
    /// Tiny clickable icon buttons drawn inside the pill.
    pub controls: Vec<PillControl>,
}

#[derive(Clone, Debug)]
pub struct PillControl {
    pub action: &'static str,
    pub icon: &'static str,
    pub tooltip: String,
    pub color: Rgba,
}

#[derive(Clone, Debug)]
pub struct ActionSpec {
    pub id: &'static str,
    pub icon: &'static str,
    pub tooltip: String,
    pub enabled: bool,
}

impl ActionSpec {
    pub fn enabled(id: &'static str, icon: &'static str, tooltip: impl Into<String>) -> Self {
        Self {
            id,
            icon,
            tooltip: tooltip.into(),
            enabled: true,
        }
    }

    pub fn disabled(id: &'static str, icon: &'static str, tooltip: impl Into<String>) -> Self {
        Self {
            id,
            icon,
            tooltip: tooltip.into(),
            enabled: false,
        }
    }
}

/// A single user-editable setting exposed by a plugin or the shell.
#[derive(Clone, Debug)]
pub struct SettingField {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: SettingKind,
    pub description: &'static str,
    pub choices: Vec<(&'static str, &'static str)>,
    pub minimum: f64,
    pub maximum: f64,
    pub step: f64,
    pub default: Value,
    pub placeholder: &'static str,
}

impl SettingField {
    pub fn toggle(key: &'static str, label: &'static str, default: bool) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Toggle,
            description: "",
            choices: Vec::new(),
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            default: Value::Bool(default),
            placeholder: "",
        }
    }

    pub fn combo(
        key: &'static str,
        label: &'static str,
        choices: Vec<(&'static str, &'static str)>,
        default: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Combo,
            description: "",
            choices,
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            default: Value::String(default.to_string()),
            placeholder: "",
        }
    }

    pub fn int(
        key: &'static str,
        label: &'static str,
        minimum: i64,
        maximum: i64,
        step: i64,
        default: i64,
    ) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Int,
            description: "",
            choices: Vec::new(),
            minimum: minimum as f64,
            maximum: maximum as f64,
            step: step as f64,
            default: Value::from(default),
            placeholder: "",
        }
    }

    pub fn float(
        key: &'static str,
        label: &'static str,
        minimum: f64,
        maximum: f64,
        step: f64,
        default: f64,
    ) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Float,
            description: "",
            choices: Vec::new(),
            minimum,
            maximum,
            step,
            default: Value::from(default),
            placeholder: "",
        }
    }

    pub fn text(
        key: &'static str,
        label: &'static str,
        placeholder: &'static str,
        default: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Text,
            description: "",
            choices: Vec::new(),
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            default: Value::String(default.to_string()),
            placeholder,
        }
    }

    pub fn opacity(
        key: &'static str,
        label: &'static str,
        default: f64,
    ) -> Self {
        Self {
            key,
            label,
            kind: SettingKind::Opacity,
            description: "",
            choices: Vec::new(),
            minimum: 0.35,
            maximum: 1.0,
            step: 0.05,
            default: Value::from(default),
            placeholder: "",
        }
    }
}

/// The kind of input a setting uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingKind {
    Toggle,
    Combo,
    Int,
    Float,
    Text,
    Opacity,
}

impl Default for SettingField {
    fn default() -> Self {
        Self {
            key: "",
            label: "",
            kind: SettingKind::Text,
            description: "",
            choices: Vec::new(),
            minimum: 0.0,
            maximum: 1.0,
            step: 1.0,
            default: Value::String(String::new()),
            placeholder: "",
        }
    }
}

#[derive(Clone, Debug)]
pub struct MenuEntry {
    pub label: String,
    pub action: Option<String>,
    pub separator: bool,
    pub disabled: bool,
}

impl MenuEntry {
    pub fn new(label: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action: Some(action.into()),
            separator: false,
            disabled: false,
        }
    }

    pub fn separator() -> Self {
        Self {
            label: String::new(),
            action: None,
            separator: true,
            disabled: false,
        }
    }
}

pub trait Plugin {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn icon(&self) -> &'static str;
    fn priority(&self) -> i32 {
        100
    }

    fn header(&self) -> Header;
    fn network_rates(&self) -> Option<(String, String)> {
        None
    }
    fn gpu_temperature(&self) -> Option<String> {
        None
    }
    fn tile_title(&self) -> String;
    fn tile_subtitle(&self) -> String;
    fn tile_status(&self) -> Status {
        self.header().status.unwrap_or(Status::Muted)
    }
    fn actions(&self) -> Vec<ActionSpec> {
        Vec::new()
    }
    fn primary(&mut self, _cx: &mut Context<DockView>) {}
    fn perform(&mut self, _action: &str, _cx: &mut Context<DockView>) {}
    fn menu(&self) -> Vec<MenuEntry> {
        Vec::new()
    }
    /// Hook run when the pill is right-clicked, before the menu opens.
    /// Return `true` to consume the click (no menu is shown).
    fn on_pill_context(&mut self, _cx: &mut Context<DockView>) -> bool {
        false
    }
    /// Whether the pill's right-click menu also lists the global entries
    /// (pill toggles are never included; this only controls "Quit PyroDock").
    /// Pill menus are plugin-specific by default.
    fn menu_includes_global(&self) -> bool {
        false
    }
    fn dropdown(&self, _key: &str) -> Vec<MenuEntry> {
        Vec::new()
    }
    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement;
    fn detail_height(&self) -> f32 {
        0.0
    }
    /// Text fields drawn by `render_detail`; the dock forwards their events.
    fn inputs(&self) -> Vec<Entity<InputState>> {
        Vec::new()
    }
    fn input_event(
        &mut self,
        _input: &Entity<InputState>,
        _event: &InputEvent,
        _cx: &mut Context<DockView>,
    ) {
    }
    /// Push values changed in the background into the text fields.
    fn sync_inputs(&mut self, _window: &mut Window, _cx: &mut Context<DockView>) {}
    fn tick(&mut self, _cx: &mut Context<DockView>) {}
    fn dispose(&mut self) {}

    /// The settings this plugin exposes in the Settings page. Empty by default.
    fn settings_fields(&self) -> Vec<SettingField> {
        Vec::new()
    }

    /// Persist and apply a mapping of setting key to value. The default
    /// implementation writes each value into the plugin's scoped config.
    fn apply_settings(&mut self, _values: &[(&str, Value)], _cx: &mut Context<DockView>) {}
}

pub fn format_rate(bps: f64) -> String {
    if bps < 1024.0 {
        format!("{bps:.0} B/s")
    } else {
        let kbps = bps / 1024.0;
        if kbps < 1024.0 {
            format!("{kbps:.0} KB/s")
        } else {
            format!("{:.1} MB/s", kbps / 1024.0)
        }
    }
}

/// Right-justify with figure spaces, matching the Python UI's stable pill widths.
pub fn rjust_figure(value: &str, width: usize) -> String {
    let count = value.chars().count();
    if count >= width {
        value.to_string()
    } else {
        format!("{}{}", "\u{2007}".repeat(width - count), value)
    }
}
