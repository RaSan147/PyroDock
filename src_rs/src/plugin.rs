use crate::theme::color;
use crate::window::DockView;
use gpui::{AnyElement, Context, KeyDownEvent, Rgba};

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
    fn text_input(&mut self, _event: &KeyDownEvent, _cx: &mut Context<DockView>) {}
    fn tick(&mut self, _cx: &mut Context<DockView>) {}
    fn dispose(&mut self) {}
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
