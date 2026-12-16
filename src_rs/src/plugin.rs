use gpui::{AnyElement, Context, FocusHandle, KeyDownEvent, Rgba};
use crate::theme::color;
use crate::window::DockView;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Status {
    Muted,
    Success,
    Warning,
    Danger,
    Accent,
}

impl Status {
    pub fn color(self) -> Rgba {
        match self {
            Status::Muted => color::TEXT_MUTED,
            Status::Success => color::SUCCESS,
            Status::Warning => color::WARNING,
            Status::Danger => color::DANGER,
            Status::Accent => color::ACCENT,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Status::Muted => "muted",
            Status::Success => "success",
            Status::Warning => "warning",
            Status::Danger => "danger",
            Status::Accent => "accent",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub label: String,
    pub status: Option<Status>,
    pub subtext: String,
    pub subtext_value: String,
    pub currency: String,
    pub currency_value: String,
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
    fn dropdown(&self, _key: &str) -> Vec<MenuEntry> {
        Vec::new()
    }
    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement;
    fn detail_height(&self) -> f32 {
        0.0
    }
    fn input_focus(&self) -> Option<FocusHandle> {
        None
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
