use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context};
use sysinfo::Gpus;

use crate::config::Config;
use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status, rjust_figure};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone)]
struct GpuSnap {
    name: String,
    vram_used_mb: u64,
    vram_total_mb: u64,
    gpu_percent: u32,
    temperature_c: Option<u32>,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum GpuMode {
    Merged,
    Single(usize),
}

impl GpuMode {
    fn from_config(value: Option<&serde_json::Value>) -> Self {
        match value {
            Some(serde_json::Value::String(s)) if s == "merged" => GpuMode::Merged,
            Some(serde_json::Value::Number(n)) => GpuMode::Single(n.as_u64().unwrap_or(0) as usize),
            _ => GpuMode::Merged,
        }
    }
}

struct GpuState {
    available: bool,
    devices: Vec<GpuSnap>,
    mode: GpuMode,
    history: VecDeque<(Instant, f32, f32, Option<f32>)>,
}

pub struct GpuPlugin {
    config: Rc<std::cell::RefCell<Config>>,
    state: Arc<std::sync::Mutex<GpuState>>,
    trigger: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl GpuPlugin {
    pub fn new(config: Rc<std::cell::RefCell<Config>>) -> Self {
        let saved_mode = config.borrow().get_scoped("gpu", "mode").cloned();
        let mode = GpuMode::from_config(saved_mode.as_ref());
        if saved_mode.is_none() {
            config.borrow_mut().set_scoped(
                "gpu",
                "mode",
                serde_json::Value::String("merged".into()),
            );
        }
        let state = Arc::new(std::sync::Mutex::new(GpuState {
            available: true,
            devices: Vec::new(),
            mode,
            history: VecDeque::with_capacity(widgets::HISTORY_LEN),
        }));
        let trigger = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_trigger = Arc::clone(&trigger);
        let thread_stop = Arc::clone(&stop);

        let join = thread::Builder::new()
            .name("gpu-monitor".into())
            .spawn(move || {
                let nvml = nvml_wrapper::Nvml::init().ok();
                let mut gpus = Gpus::new().ok();
                if nvml.is_none() && gpus.is_none() {
                    if let Ok(mut state) = thread_state.lock() {
                        state.available = false;
                    }
                    return;
                }
                loop {
                    let mut waited = 0u64;
                    let interval = widgets::SAMPLE_INTERVAL.as_millis() as u64;
                    while waited < interval && !thread_stop.load(Ordering::Relaxed) {
                        if thread_trigger.swap(false, Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                        waited += 100;
                    }
                    if thread_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let mut devices = Vec::new();
                    if let Some(gpus) = gpus.as_mut() {
                        gpus.refresh(true);
                        let nvml_devices =
                            nvml.as_ref().map(read_nvml_snapshots).unwrap_or_default();
                        for (i, gpu) in gpus.iter().enumerate() {
                            let name = gpu
                                .model()
                                .map(str::to_owned)
                                .unwrap_or_else(|| format!("GPU {i}"));
                            let vendor = gpu.vendor().unwrap_or_default();
                            let temperature_c = if vendor.to_ascii_lowercase().contains("nvidia") {
                                nvml_devices
                                    .iter()
                                    .find(|device| names_match(&name, &device.name))
                                    .and_then(|device| device.temperature_c)
                            } else {
                                None
                            };
                            devices.push(GpuSnap {
                                name,
                                vram_used_mb: gpu.used_memory().unwrap_or(0) / 1024 / 1024,
                                vram_total_mb: gpu.total_memory().unwrap_or(0) / 1024 / 1024,
                                gpu_percent: gpu.usage().unwrap_or(0.0).clamp(0.0, 100.0) as u32,
                                temperature_c,
                            });
                        }
                    }
                    if devices.is_empty() {
                        if let Some(nvml) = nvml.as_ref() {
                            devices = read_nvml_snapshots(nvml);
                        }
                    }
                    let mode = thread_state
                        .lock()
                        .map(|state| normalize_page_mode(state.mode, devices.len()))
                        .unwrap_or(GpuMode::Merged);
                    let values = selected_values_from(&devices, mode);
                    let temperature = selected_temperature_from(&devices, mode).map(|t| t as f32);
                    if let Ok(mut state) = thread_state.lock() {
                        state.available = !devices.is_empty();
                        state.devices = devices;
                        state
                            .history
                            .push_back((Instant::now(), values.0, values.1, temperature));
                        while state.history.len() > widgets::HISTORY_LEN {
                            state.history.pop_front();
                        }
                    }
                }
            })
            .ok();

        Self {
            config,
            state,
            trigger,
            stop,
            join,
        }
    }

    fn normalize_mode(&self, state: &mut GpuState) {
        if state.available && state.history.is_empty() {
            return;
        }
        let mode = normalize_page_mode(state.mode, state.devices.len());
        if mode != state.mode {
            state.mode = mode;
            self.config.borrow_mut().set_scoped(
                "gpu",
                "mode",
                serde_json::Value::String("merged".into()),
            );
        }
    }

    fn cycle_mode(&mut self) -> Option<String> {
        let mut state = self.state.lock().ok()?;
        self.normalize_mode(&mut state);
        if state.devices.is_empty() {
            return None;
        }
        let count = state.devices.len();
        let modes: Vec<GpuMode> = std::iter::once(GpuMode::Merged)
            .chain((0..count).map(GpuMode::Single))
            .collect();
        let pos = modes.iter().position(|m| *m == state.mode).unwrap_or(0);
        state.mode = modes[(pos + 1) % modes.len()];
        let value = match state.mode {
            GpuMode::Merged => serde_json::Value::String("merged".into()),
            GpuMode::Single(index) => serde_json::Value::from(index),
        };
        drop(state);
        self.config.borrow_mut().set_scoped("gpu", "mode", value);
        self.trigger.store(true, Ordering::Relaxed);
        None
    }

    fn displayed(&self) -> Option<Merged> {
        let mut state = self.state.lock().ok()?;
        self.normalize_mode(&mut state);
        if state.devices.is_empty() {
            return None;
        }
        match state.mode {
            GpuMode::Merged => {
                let count = state.devices.len() as u64;
                let vram_used_mb = state.devices.iter().map(|d| d.vram_used_mb).sum();
                let vram_total_mb = state.devices.iter().map(|d| d.vram_total_mb).sum();
                let gpu_percent =
                    state.devices.iter().map(|d| d.gpu_percent).sum::<u32>() / count as u32;
                let temperature_c = selected_temperature_from(&state.devices, state.mode);
                Some(Merged {
                    vram_used_mb,
                    vram_total_mb,
                    gpu_percent,
                    temperature_c,
                })
            }
            GpuMode::Single(index) => {
                let device = state.devices.get(index).or_else(|| state.devices.first())?;
                Some(Merged {
                    vram_used_mb: device.vram_used_mb,
                    vram_total_mb: device.vram_total_mb,
                    gpu_percent: device.gpu_percent,
                    temperature_c: selected_temperature_from(&state.devices, state.mode),
                })
            }
        }
    }
}

fn names_match(left: &str, right: &str) -> bool {
    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    !left.is_empty() && !right.is_empty() && (left.contains(&right) || right.contains(&left))
}

fn read_nvml_snapshots(nvml: &nvml_wrapper::Nvml) -> Vec<GpuSnap> {
    let count = nvml.device_count().unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let device = nvml.device_by_index(i).ok()?;
            let memory = device.memory_info().ok();
            let util = device.utilization_rates().ok();
            let name = device.name().unwrap_or_else(|_| format!("GPU {i}"));
            let temperature_c = device
                .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                .ok();
            Some(GpuSnap {
                name,
                vram_used_mb: memory.as_ref().map(|m| m.used / 1024 / 1024).unwrap_or(0),
                vram_total_mb: memory.as_ref().map(|m| m.total / 1024 / 1024).unwrap_or(0),
                gpu_percent: util.as_ref().map(|u| u.gpu).unwrap_or(0),
                temperature_c,
            })
        })
        .collect()
}

fn selected_values(state: &GpuState) -> (f32, f32) {
    selected_values_from(&state.devices, state.mode)
}

fn selected_temperature_from(devices: &[GpuSnap], mode: GpuMode) -> Option<u32> {
    match mode {
        GpuMode::Merged => devices
            .iter()
            .filter_map(|device| device.temperature_c)
            .max(),
        GpuMode::Single(index) => devices
            .get(index)
            .or_else(|| devices.first())
            .and_then(|device| device.temperature_c),
    }
}

fn normalize_page_mode(mode: GpuMode, device_count: usize) -> GpuMode {
    match mode {
        GpuMode::Single(index) if index >= device_count => GpuMode::Merged,
        mode => mode,
    }
}

fn selected_values_from(devices: &[GpuSnap], mode: GpuMode) -> (f32, f32) {
    match mode {
        GpuMode::Merged => {
            if devices.is_empty() {
                (0.0, 0.0)
            } else {
                let used: u64 = devices.iter().map(|d| d.vram_used_mb).sum();
                let total: u64 = devices.iter().map(|d| d.vram_total_mb).sum();
                let gpu = devices.iter().map(|d| d.gpu_percent).sum::<u32>() as f32
                    / devices.len() as f32;
                (
                    gpu,
                    if total > 0 {
                        used as f32 * 100.0 / total as f32
                    } else {
                        0.0
                    },
                )
            }
        }
        GpuMode::Single(index) => {
            let device = devices.get(index).or_else(|| devices.first());
            match device {
                Some(d) => (
                    d.gpu_percent as f32,
                    if d.vram_total_mb > 0 {
                        d.vram_used_mb as f32 * 100.0 / d.vram_total_mb as f32
                    } else {
                        0.0
                    },
                ),
                None => (0.0, 0.0),
            }
        }
    }
}

struct Merged {
    vram_used_mb: u64,
    vram_total_mb: u64,
    gpu_percent: u32,
    temperature_c: Option<u32>,
}

impl Plugin for GpuPlugin {
    fn id(&self) -> &'static str {
        "gpu"
    }
    fn name(&self) -> &'static str {
        "GPU"
    }
    fn icon(&self) -> &'static str {
        "gpu"
    }
    fn priority(&self) -> i32 {
        10
    }

    fn header(&self) -> Header {
        let Some(merged) = self.displayed() else {
            let available = self.state.lock().map(|s| s.available).unwrap_or(false);
            return Header {
                label: if available {
                    "GPU -".into()
                } else {
                    "No GPU detected".into()
                },
                status: Some(Status::Muted),
                ..Default::default()
            };
        };
        let pct = rjust_figure(&format!("{}", merged.gpu_percent), 3);
        let vram_used = rjust_figure(&format!("{:.1}", merged.vram_used_mb as f64 / 1024.0), 5);
        let vram_total = rjust_figure(&format!("{:.0}", merged.vram_total_mb as f64 / 1024.0), 4);
        let status = threshold_status(merged.gpu_percent as f32);
        let memory = if merged.vram_total_mb > 0 {
            format!("{vram_used}/{vram_total}G")
        } else {
            format!("{:.1}G used", merged.vram_used_mb as f64 / 1024.0)
        };
        Header {
            label: format!("GPU {pct}% · {memory}"),
            status: Some(status),
            ..Default::default()
        }
    }

    fn gpu_temperature(&self) -> Option<String> {
        self.displayed()
            .and_then(|m| m.temperature_c)
            .map(|t| format!("GPU {t}°C"))
    }

    fn tile_title(&self) -> String {
        let Ok(mut state) = self.state.lock() else {
            return "GPU".into();
        };
        self.normalize_mode(&mut state);
        if !state.available {
            return "No GPU detected".into();
        }
        if state.devices.is_empty() {
            return "No devices".into();
        }
        match state.mode {
            GpuMode::Merged => {
                let count = state.devices.len();
                let gpu = state.devices.iter().map(|d| d.gpu_percent).sum::<u32>() / count as u32;
                format!("All GPUs ({count}) · GPU {gpu}%")
            }
            GpuMode::Single(index) => {
                let d = state.devices.get(index).or(state.devices.first()).unwrap();
                format!("{} · GPU {}%", d.name, d.gpu_percent)
            }
        }
    }

    fn tile_subtitle(&self) -> String {
        let Ok(mut state) = self.state.lock() else {
            return String::new();
        };
        self.normalize_mode(&mut state);
        if !state.available {
            return "GPU counters unavailable".into();
        }
        let memory = match state.mode {
            GpuMode::Merged => {
                let used: u64 = state.devices.iter().map(|d| d.vram_used_mb).sum();
                let total: u64 = state.devices.iter().map(|d| d.vram_total_mb).sum();
                if total > 0 {
                    format!(
                        "GPU memory {:.1}/{:.1} GB",
                        used as f64 / 1024.0,
                        total as f64 / 1024.0
                    )
                } else {
                    format!("GPU memory {:.1} GB used", used as f64 / 1024.0)
                }
            }
            GpuMode::Single(index) => {
                let Some(d) = state.devices.get(index).or(state.devices.first()) else {
                    return String::new();
                };
                if d.vram_total_mb > 0 {
                    format!(
                        "GPU memory {:.1}/{:.1} GB",
                        d.vram_used_mb as f64 / 1024.0,
                        d.vram_total_mb as f64 / 1024.0
                    )
                } else {
                    format!("GPU memory {:.1} GB used", d.vram_used_mb as f64 / 1024.0)
                }
            }
        };
        match selected_temperature_from(&state.devices, state.mode) {
            Some(temperature) => format!("{memory} · {temperature}°C"),
            None => memory,
        }
    }

    fn tile_status(&self) -> Status {
        let Ok(mut state) = self.state.lock() else {
            return Status::Muted;
        };
        self.normalize_mode(&mut state);
        if !state.available || state.devices.is_empty() {
            return Status::Muted;
        }
        threshold_status(selected_values(&state).0)
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![ActionSpec::enabled(
            "cycle",
            "chevron-right",
            "Next GPU / display mode",
        )]
    }

    fn primary(&mut self, _cx: &mut Context<DockView>) {
        let _ = self.cycle_mode();
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        match action {
            "cycle" => {
                let _ = self.cycle_mode();
            }
            "refresh" => self.trigger.store(true, Ordering::Relaxed),
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        vec![
            MenuEntry::new("Cycle display mode", "cycle"),
            MenuEntry::new("Refresh now", "refresh"),
        ]
    }

    fn render_detail(&self, _cx: &mut Context<DockView>) -> AnyElement {
        let samples: Vec<(Instant, f32, f32, Option<f32>)> = self
            .state
            .lock()
            .map(|s| s.history.iter().copied().collect())
            .unwrap_or_default();
        let gpu_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.1)).collect();
        let vram_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.2)).collect();
        let temperature_samples: Vec<(Instant, f32)> = samples
            .iter()
            .filter_map(|s| s.3.map(|temperature| (s.0, temperature)))
            .collect();
        widgets::chart_panel(
            [
                ("GPU", color::ACCENT),
                ("VRAM", color::WARNING),
                ("Temp °C", color::DANGER),
            ],
            "0–100% / °C",
            vec![
                widgets::ChartSeries::new(gpu_samples, color::ACCENT),
                widgets::ChartSeries::new(vram_samples, color::WARNING),
                widgets::ChartSeries::new(temperature_samples, color::DANGER),
            ],
            52.0,
        )
    }

    fn detail_height(&self) -> f32 {
        70.0
    }

    fn dispose(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn threshold_status(percent: f32) -> Status {
    if percent < 40.0 {
        Status::Success
    } else if percent < 75.0 {
        Status::Warning
    } else {
        Status::Danger
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(temperature_c: Option<u32>) -> GpuSnap {
        GpuSnap {
            name: "GPU".into(),
            vram_used_mb: 0,
            vram_total_mb: 0,
            gpu_percent: 0,
            temperature_c,
        }
    }

    #[test]
    fn single_mode_uses_the_selected_gpu_temperature() {
        let devices = [gpu(Some(52)), gpu(Some(71))];

        assert_eq!(
            selected_temperature_from(&devices, GpuMode::Single(1)),
            Some(71)
        );
    }

    #[test]
    fn merged_mode_uses_the_hottest_reported_temperature() {
        let devices = [gpu(Some(52)), gpu(None), gpu(Some(71))];

        assert_eq!(
            selected_temperature_from(&devices, GpuMode::Merged),
            Some(71)
        );
    }

    #[test]
    fn missing_gpu_page_falls_back_to_merged_page() {
        assert!(normalize_page_mode(GpuMode::Single(1), 1) == GpuMode::Merged);
        assert!(normalize_page_mode(GpuMode::Single(0), 1) == GpuMode::Single(0));
    }
}
