use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context};

use crate::config::Config;
use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status, rjust_figure};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone)]
struct GpuSnap {
    index: usize,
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
    history: VecDeque<(Instant, f32, f32)>,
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
        let mode = GpuMode::from_config(config.borrow().get_scoped("gpu", "mode"));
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
                let Some(nvml) = nvml else {
                    if let Ok(mut state) = thread_state.lock() {
                        state.available = false;
                    }
                    return;
                };
                let count = nvml.device_count().unwrap_or(0);
                if count == 0 {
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
                    for i in 0..count {
                        let Ok(device) = nvml.device_by_index(i) else {
                            continue;
                        };
                        let memory = device.memory_info().ok();
                        let util = device.utilization_rates().ok();
                        let name = device.name().unwrap_or_else(|_| format!("GPU {i}"));
                        let temp = device
                            .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                            .ok();
                        devices.push(GpuSnap {
                            index: i as usize,
                            name,
                            vram_used_mb: memory.as_ref().map(|m| m.used / 1024 / 1024).unwrap_or(0),
                            vram_total_mb: memory.as_ref().map(|m| m.total / 1024 / 1024).unwrap_or(0),
                            gpu_percent: util.as_ref().map(|u| u.gpu).unwrap_or(0),
                            temperature_c: temp,
                        });
                    }
                    let mode = thread_state
                        .lock()
                        .map(|state| state.mode)
                        .unwrap_or(GpuMode::Merged);
                    let values = selected_values_from(&devices, mode);
                    if let Ok(mut state) = thread_state.lock() {
                        state.available = true;
                        state.devices = devices;
                        state.history.push_back((Instant::now(), values.0, values.1));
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

    fn cycle_mode(&mut self) -> Option<String> {
        let mut state = self.state.lock().ok()?;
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
        let state = self.state.lock().ok()?;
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
                let temperature_c = state.devices.iter().filter_map(|d| d.temperature_c).max();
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
                    temperature_c: device.temperature_c,
                })
            }
        }
    }
}

fn selected_values(state: &GpuState) -> (f32, f32) {
    selected_values_from(&state.devices, state.mode)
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
                (gpu, if total > 0 { used as f32 * 100.0 / total as f32 } else { 0.0 })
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
                label: if available { "GPU -".into() } else { "No NVIDIA GPU".into() },
                status: Some(Status::Muted),
                ..Default::default()
            };
        };
        let pct = rjust_figure(&format!("{}", merged.gpu_percent), 3);
        let vram_used = rjust_figure(&format!("{:.1}", merged.vram_used_mb as f64 / 1024.0), 5);
        let vram_total = rjust_figure(&format!("{:.0}", merged.vram_total_mb as f64 / 1024.0), 4);
        let status = threshold_status(merged.gpu_percent as f32);
        Header {
            label: format!("GPU {pct}% · {vram_used}/{vram_total}G"),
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
        let Ok(state) = self.state.lock() else {
            return "GPU".into();
        };
        if !state.available {
            return "No NVIDIA GPU".into();
        }
        if state.devices.is_empty() {
            return "No devices".into();
        }
        match state.mode {
            GpuMode::Merged => {
                let count = state.devices.len();
                let gpu = state.devices.iter().map(|d| d.gpu_percent).sum::<u32>() / count as u32;
                format!("{count} GPUs · GPU {gpu}%")
            }
            GpuMode::Single(index) => {
                let d = state.devices.get(index).or(state.devices.first()).unwrap();
                format!("{} · GPU {}%", d.name, d.gpu_percent)
            }
        }
    }

    fn tile_subtitle(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return String::new();
        };
        if !state.available {
            return "NVML unavailable".into();
        }
        match state.mode {
            GpuMode::Merged => {
                let used: u64 = state.devices.iter().map(|d| d.vram_used_mb).sum();
                let total: u64 = state.devices.iter().map(|d| d.vram_total_mb).sum();
                format!("VRAM {:.1}/{:.1} GB", used as f64 / 1024.0, total as f64 / 1024.0)
            }
            GpuMode::Single(index) => {
                let Some(d) = state.devices.get(index).or(state.devices.first()) else {
                    return String::new();
                };
                format!(
                    "VRAM {:.1}/{:.1} GB",
                    d.vram_used_mb as f64 / 1024.0,
                    d.vram_total_mb as f64 / 1024.0
                )
            }
        }
    }

    fn tile_status(&self) -> Status {
        let Ok(state) = self.state.lock() else {
            return Status::Muted;
        };
        if !state.available || state.devices.is_empty() {
            return Status::Muted;
        }
        threshold_status(selected_values(&state).0)
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![ActionSpec::enabled("cycle", "refresh", "Cycle display mode")]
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
        let samples: Vec<(Instant, f32, f32)> = self
            .state
            .lock()
            .map(|s| s.history.iter().copied().collect())
            .unwrap_or_default();
        let gpu_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.1)).collect();
        let vram_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.2)).collect();
        widgets::chart_panel(
            [("GPU", color::ACCENT), ("VRAM", color::WARNING)],
            "0–100%",
            vec![
                widgets::ChartSeries::new(gpu_samples, color::ACCENT),
                widgets::ChartSeries::new(vram_samples, color::WARNING),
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
