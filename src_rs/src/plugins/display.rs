use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ddc_hi::{Ddc, Display};
use gpui::prelude::*;
use gpui::{AnyElement, Context};

use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

const BRIGHTNESS_STEP: i32 = 5;
const VCP_BRIGHTNESS: u8 = 0x10;
const VCP_CONTRAST: u8 = 0x12;

#[derive(Default)]
struct DisplayState {
    names: Vec<String>,
    selected: usize,
    brightness: Option<i32>,
    contrast: Option<i32>,
    brightness_error: String,
    contrast_error: String,
    subtitle_override: String,
    status: Option<Status>,
    notice: Option<(String, std::time::Instant)>,
}

enum DisplayCommand {
    Discover,
    Read(usize),
    Set {
        index: usize,
        brightness: bool,
        value: i32,
    },
    Scale {
        index: usize,
        direction: i32,
    },
}

pub struct DisplayPlugin {
    state: Arc<Mutex<DisplayState>>,
    tx: mpsc::Sender<DisplayCommand>,
}

impl DisplayPlugin {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(DisplayState::default()));
        let (tx, rx) = mpsc::channel::<DisplayCommand>();
        let worker_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("display-control".into())
            .spawn(move || {
                while let Ok(command) = rx.recv() {
                    match command {
                        DisplayCommand::Discover => discover(&worker_state),
                        DisplayCommand::Read(index) => read(&worker_state, index),
                        DisplayCommand::Set {
                            index,
                            brightness,
                            value,
                        } => {
                            if let Err(error) = set_value(index, brightness, value) {
                                let mut state = worker_state.lock().unwrap();
                                state.notice = Some((
                                    format!("Display control failed: {error}"),
                                    std::time::Instant::now(),
                                ));
                                state.status = Some(Status::Danger);
                            }
                            read(&worker_state, index);
                        }
                        DisplayCommand::Scale { index, direction } => {
                            scale(&worker_state, index, direction)
                        }
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            })
            .ok();
        let _ = tx.send(DisplayCommand::Discover);
        Self { state, tx }
    }
}

impl Plugin for DisplayPlugin {
    fn id(&self) -> &'static str {
        "display"
    }
    fn name(&self) -> &'static str {
        "Display"
    }
    fn icon(&self) -> &'static str {
        "monitor"
    }
    fn priority(&self) -> i32 {
        25
    }

    fn header(&self) -> Header {
        Header {
            label: "Display".into(),
            status: Some(Status::Muted),
            ..Default::default()
        }
    }

    fn tile_title(&self) -> String {
        "Display control".into()
    }

    fn tile_subtitle(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return String::new();
        };
        if let Some((notice, at)) = &state.notice {
            if at.elapsed() < Duration::from_secs(5) {
                return notice.clone();
            }
        }
        if !state.subtitle_override.is_empty() {
            return state.subtitle_override.clone();
        }
        if state.names.is_empty() {
            "No DDC/CI monitors were found".into()
        } else {
            format!(
                "Ctrl+Alt+F9/F10: brightness ±{BRIGHTNESS_STEP} points; contrast follows its ratio"
            )
        }
    }

    fn tile_status(&self) -> Status {
        self.state
            .lock()
            .ok()
            .and_then(|s| s.status)
            .unwrap_or(Status::Muted)
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![ActionSpec::enabled(
            "refresh",
            "refresh",
            "Refresh monitor values",
        )]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        let selected = self.state.lock().map(|s| s.selected).unwrap_or(0);
        if let Some((kind, value)) = action.split_once(':') {
            if let Ok(value) = value.parse::<i32>() {
                let value = value.clamp(0, 100);
                match kind {
                    "preview_brightness" => {
                        if let Ok(mut state) = self.state.lock() {
                            state.brightness = Some(value);
                            state.brightness_error.clear();
                        }
                        return;
                    }
                    "preview_contrast" => {
                        if let Ok(mut state) = self.state.lock() {
                            state.contrast = Some(value);
                            state.contrast_error.clear();
                        }
                        return;
                    }
                    "set_brightness" => {
                        let _ = self.tx.send(DisplayCommand::Set {
                            index: selected,
                            brightness: true,
                            value,
                        });
                        return;
                    }
                    "set_contrast" => {
                        let _ = self.tx.send(DisplayCommand::Set {
                            index: selected,
                            brightness: false,
                            value,
                        });
                        return;
                    }
                    _ => {}
                }
            }
        }
        match action {
            "refresh" => {
                let _ = self.tx.send(DisplayCommand::Read(selected));
            }
            "monitor_prev" | "monitor_next" => {
                let len = self.state.lock().map(|s| s.names.len()).unwrap_or(0);
                if len > 0 {
                    let next = if action == "monitor_prev" {
                        (selected + len - 1) % len
                    } else {
                        (selected + 1) % len
                    };
                    if let Ok(mut state) = self.state.lock() {
                        state.selected = next;
                        state.brightness = None;
                        state.contrast = None;
                    }
                    let _ = self.tx.send(DisplayCommand::Read(next));
                }
            }
            "brightness_down" => {
                let value = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|s| s.brightness)
                    .map(|b| (b - BRIGHTNESS_STEP).max(0))
                    .unwrap_or(0);
                let _ = self.tx.send(DisplayCommand::Set {
                    index: selected,
                    brightness: true,
                    value,
                });
            }
            "brightness_up" => {
                let value = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|s| s.brightness)
                    .map(|b| (b + BRIGHTNESS_STEP).min(100))
                    .unwrap_or(50);
                let _ = self.tx.send(DisplayCommand::Set {
                    index: selected,
                    brightness: true,
                    value,
                });
            }
            "contrast_down" => {
                let value = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|s| s.contrast)
                    .map(|c| (c - BRIGHTNESS_STEP).max(0))
                    .unwrap_or(0);
                let _ = self.tx.send(DisplayCommand::Set {
                    index: selected,
                    brightness: false,
                    value,
                });
            }
            "contrast_up" => {
                let value = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|s| s.contrast)
                    .map(|c| (c + BRIGHTNESS_STEP).min(100))
                    .unwrap_or(50);
                let _ = self.tx.send(DisplayCommand::Set {
                    index: selected,
                    brightness: false,
                    value,
                });
            }
            "scale_down" => {
                let _ = self.tx.send(DisplayCommand::Scale {
                    index: selected,
                    direction: -1,
                });
            }
            "scale_up" => {
                let _ = self.tx.send(DisplayCommand::Scale {
                    index: selected,
                    direction: 1,
                });
            }
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        vec![
            MenuEntry::new("Refresh monitor values", "refresh"),
            MenuEntry::separator(),
            MenuEntry::new("Lower brightness + contrast", "scale_down"),
            MenuEntry::new("Raise brightness + contrast", "scale_up"),
        ]
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let (name, bright, contrast, bright_err, contrast_err) = {
            let Ok(state) = self.state.lock() else {
                return gpui::div().into_any_element();
            };
            (
                state
                    .names
                    .get(state.selected)
                    .cloned()
                    .unwrap_or_else(|| "No monitor".into()),
                state.brightness,
                state.contrast,
                state.brightness_error.clone(),
                state.contrast_error.clone(),
            )
        };
        let row = widgets::previous_next_selector(
            cx,
            "display",
            "monitor_prev",
            "monitor_next",
            widgets::detail_text(format!("Monitor: {name}"), color::TEXT_SECONDARY()),
            // widgets::NavigationIcon::Text("‹"),
            // widgets::NavigationIcon::Text("›"),
            widgets::NavigationIcon::Svg("chevron-left"),
            widgets::NavigationIcon::Svg("chevron-right"),
        );
        let brightness = slider_row(cx, "Brightness", "brightness", bright, &bright_err);
        let contrast = slider_row(cx, "Contrast", "contrast", contrast, &contrast_err);
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(3.))
            .pt(gpui::px(2.))
            .child(row)
            .child(brightness)
            .child(contrast)
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        92.0
    }
}

fn slider_row(
    cx: &mut Context<DockView>,
    label: &'static str,
    control: &'static str,
    value: Option<i32>,
    error: &str,
) -> AnyElement {
    let value_text = value.map(|v| v.to_string()).unwrap_or_else(|| "--".into());
    let text_color = if error.is_empty() {
        color::TEXT_PRIMARY()
    } else {
        color::DANGER()
    };
    gpui::div()
        .flex()
        .items_center()
        .gap(gpui::px(5.))
        .child(
            gpui::div()
                .w(gpui::px(66.))
                .text_size(gpui::px(10.))
                .text_color(color::TEXT_SECONDARY())
                .child(label),
        )
        .child(widgets::slider(cx, "display", control, value))
        .child(
            gpui::div()
                .w(gpui::px(28.))
                .flex()
                .justify_end()
                .text_size(gpui::px(10.))
                .text_color(text_color)
                .child(value_text),
        )
        .into_any_element()
}

fn displays() -> Vec<Display> {
    let all = Display::enumerate();
    // ddc-hi can enumerate the same physical monitors through both the Windows
    // monitor-config API and NVAPI on NVIDIA systems. Prefer WinAPI to preserve
    // the full Windows monitor list without duplicate entries.
    if all
        .iter()
        .any(|display| display.info.backend == ddc_hi::Backend::WinApi)
    {
        all.into_iter()
            .filter(|display| display.info.backend == ddc_hi::Backend::WinApi)
            .collect()
    } else {
        all
    }
}

fn discover(state: &Arc<Mutex<DisplayState>>) {
    let mut monitors = displays();
    let names: Vec<String> = monitors
        .iter_mut()
        .enumerate()
        .map(|(index, display)| {
            let _ = display.update_capabilities();
            let model = display
                .info
                .model_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| display.info.id.clone());
            format!("{model} · {}", index + 1)
        })
        .collect();
    let has_names = !names.is_empty();
    if let Ok(mut state) = state.lock() {
        state.names = names;
        state.selected = 0;
        if !has_names {
            state.subtitle_override = "No DDC/CI monitors were found".into();
            state.status = Some(Status::Muted);
        }
    }
    if has_names {
        read(state, 0);
    }
}

fn read(state: &Arc<Mutex<DisplayState>>, index: usize) {
    let monitors = displays();
    let Some(mut display) = monitors.into_iter().nth(index) else {
        return;
    };
    let mut get = |code: u8| {
        let mut result = display
            .handle
            .get_vcp_feature(code)
            .map(|v| v.value() as i32);
        for _ in 0..3 {
            if result.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(120));
            result = display
                .handle
                .get_vcp_feature(code)
                .map(|v| v.value() as i32);
        }
        result
    };
    let brightness = get(VCP_BRIGHTNESS);
    let contrast = get(VCP_CONTRAST);

    // A Move happens through into_iter above, so re-enumerate for the error messages is
    // unnecessary; the errors are formatted from the results themselves.
    let (brightness, bright_err) = match brightness {
        Ok(value) => (Some(value), String::new()),
        Err(error) => (None, friendly_error(&error.to_string())),
    };
    let (contrast, contrast_err) = match contrast {
        Ok(value) => (Some(value), String::new()),
        Err(error) => (None, friendly_error(&error.to_string())),
    };
    if let Ok(mut state) = state.lock() {
        if state.selected != index {
            return;
        }
        state.brightness = brightness;
        state.contrast = contrast;
        state.brightness_error = bright_err;
        state.contrast_error = contrast_err;
        let errors: Vec<String> = [
            ("brightness", state.brightness_error.clone()),
            ("contrast", state.contrast_error.clone()),
        ]
        .into_iter()
        .filter(|(_, error)| !error.is_empty())
        .map(|(name, error)| format!("{name}: {error}"))
        .collect();
        state.subtitle_override = if errors.is_empty() {
            state.names.get(index).cloned().unwrap_or_default()
        } else {
            errors.join(" · ")
        };
        state.status = Some(if errors.is_empty() {
            Status::Success
        } else {
            Status::Danger
        });
        state.notice = None;
    }
}

fn friendly_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("checksum") || lower.contains("-1071241845") {
        "DDC/CI read failed (checksum), try Refresh".into()
    } else if raw.chars().count() > 60 {
        format!("{}...", raw.chars().take(57).collect::<String>())
    } else {
        raw.to_string()
    }
}

fn set_value(index: usize, brightness: bool, value: i32) -> Result<(), String> {
    let mut monitors = displays();
    let Some(display) = monitors.get_mut(index) else {
        return Err("monitor index out of range".into());
    };
    display.update_capabilities().ok();
    let code = if brightness {
        VCP_BRIGHTNESS
    } else {
        VCP_CONTRAST
    };
    display
        .handle
        .set_vcp_feature(code, value.clamp(0, 100) as u16)
        .map_err(|e| e.to_string())
}

fn scale(state: &Arc<Mutex<DisplayState>>, index: usize, direction: i32) {
    let mut monitors = displays();
    let Some(display) = monitors.get_mut(index) else {
        return;
    };
    let result = (|| -> Result<(i32, i32), String> {
        let brightness = display
            .handle
            .get_vcp_feature(VCP_BRIGHTNESS)
            .map_err(|e| e.to_string())?
            .value() as i32;
        let contrast = display
            .handle
            .get_vcp_feature(VCP_CONTRAST)
            .map_err(|e| e.to_string())?
            .value() as i32;
        let ratio = if brightness > 0 {
            contrast as f32 / brightness as f32
        } else {
            0.0
        };
        let new_brightness = (brightness + direction * BRIGHTNESS_STEP).clamp(0, 100);
        let new_contrast = if brightness > 0 {
            (ratio * new_brightness as f32 + 0.5).floor() as i32
        } else {
            contrast
        }
        .clamp(0, 100);
        display
            .handle
            .set_vcp_feature(VCP_BRIGHTNESS, new_brightness as u16)
            .map_err(|e| e.to_string())?;
        display
            .handle
            .set_vcp_feature(VCP_CONTRAST, new_contrast as u16)
            .map_err(|e| e.to_string())?;
        Ok((new_brightness, new_contrast))
    })();
    match result {
        Ok((brightness, contrast)) => {
            if let Ok(mut state) = state.lock() {
                state.brightness = Some(brightness);
                state.contrast = Some(contrast);
                state.status = Some(Status::Success);
            }
            read(state, index);
        }
        Err(error) => {
            if let Ok(mut state) = state.lock() {
                state.notice = Some((
                    format!("Display adjustment incomplete: {error}"),
                    std::time::Instant::now(),
                ));
                state.status = Some(Status::Danger);
            }
        }
    }
}
