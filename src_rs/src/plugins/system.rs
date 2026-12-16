use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context};
use sysinfo::{Networks, System};

use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status, format_rate, rjust_figure};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone, Default)]
struct Snapshot {
    cpu_percent: f32,
    ram_used_gb: f64,
    ram_total_gb: f64,
    ram_percent: f32,
    net_down_bps: f64,
    net_up_bps: f64,
}

struct SystemState {
    available: bool,
    snapshot: Option<Snapshot>,
    history: VecDeque<(Instant, f32, f32, f64)>,
}

pub struct SystemPlugin {
    state: Arc<std::sync::Mutex<SystemState>>,
    trigger: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl SystemPlugin {
    pub fn new() -> Self {
        let state = Arc::new(std::sync::Mutex::new(SystemState {
            available: true,
            snapshot: None,
            history: VecDeque::with_capacity(widgets::HISTORY_LEN),
        }));
        let trigger = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));

        let thread_state = Arc::clone(&state);
        let thread_trigger = Arc::clone(&trigger);
        let thread_stop = Arc::clone(&stop);

        let join = thread::Builder::new()
            .name("system-monitor".into())
            .spawn(move || {
                let mut system = System::new();
                system.refresh_memory();
                system.refresh_cpu_usage();
                let mut networks = Networks::new_with_refreshed_list();
                let mut prev_time = Instant::now();
                let mut prev_down: u64 = networks
                    .iter()
                    .map(|(_, data)| data.total_received())
                    .sum();
                let mut prev_up: u64 = networks
                    .iter()
                    .map(|(_, data)| data.total_transmitted())
                    .sum();
                let mut smooth_down = 0.0_f64;
                let mut smooth_up = 0.0_f64;
                // Let the CPU counters settle so the first reading is meaningful.
                thread::sleep(Duration::from_millis(600));

                loop {
                    // Sleep in small slices so refresh requests feel immediate.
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

                    system.refresh_cpu_usage();
                    system.refresh_memory();
                    networks.refresh();
                    let now = Instant::now();
                    let down_total: u64 = networks
                        .iter()
                        .map(|(_, data)| data.total_received())
                        .sum();
                    let up_total: u64 = networks
                        .iter()
                        .map(|(_, data)| data.total_transmitted())
                        .sum();
                    let dt = (now - prev_time).as_secs_f64().max(0.1);
                    let raw_down = down_total.saturating_sub(prev_down) as f64 / dt;
                    let raw_up = up_total.saturating_sub(prev_up) as f64 / dt;
                    let alpha = 1.0 - (-dt / 3.0).exp();
                    smooth_down += alpha * (raw_down - smooth_down);
                    smooth_up += alpha * (raw_up - smooth_up);
                    prev_time = now;
                    prev_down = down_total;
                    prev_up = up_total;

                    let cpu = system.global_cpu_usage();
                    let total_mem = system.total_memory() as f64;
                    let used_mem = system.used_memory() as f64;
                    let snapshot = Snapshot {
                        cpu_percent: cpu,
                        ram_used_gb: used_mem / 1024.0 / 1024.0 / 1024.0,
                        ram_total_gb: total_mem / 1024.0 / 1024.0 / 1024.0,
                        ram_percent: if total_mem > 0.0 {
                            (used_mem * 100.0 / total_mem) as f32
                        } else {
                            0.0
                        },
                        net_down_bps: smooth_down,
                        net_up_bps: smooth_up,
                    };

                    if let Ok(mut state) = thread_state.lock() {
                        state.snapshot = Some(snapshot.clone());
                        state.history.push_back((
                            now,
                            snapshot.cpu_percent,
                            snapshot.ram_percent,
                            snapshot.net_down_bps + snapshot.net_up_bps,
                        ));
                        while state.history.len() > widgets::HISTORY_LEN {
                            state.history.pop_front();
                        }
                    }
                }
            })
            .ok();

        Self {
            state,
            trigger,
            stop,
            join,
        }
    }

    fn snapshot(&self) -> Option<Snapshot> {
        self.state.lock().ok()?.snapshot.clone()
    }
}

impl Plugin for SystemPlugin {
    fn id(&self) -> &'static str {
        "system"
    }
    fn name(&self) -> &'static str {
        "System"
    }
    fn icon(&self) -> &'static str {
        "activity"
    }
    fn priority(&self) -> i32 {
        15
    }

    fn header(&self) -> Header {
        let snapshot = self.snapshot();
        match snapshot {
            None => Header {
                label: "CPU -".into(),
                status: Some(Status::Muted),
                ..Default::default()
            },
            Some(snap) => {
                let pct = rjust_figure(&format!("{:.0}", snap.cpu_percent), 3);
                let ram_used = rjust_figure(&format!("{:.1}", snap.ram_used_gb), 5);
                let ram_total = rjust_figure(&format!("{:.0}", snap.ram_total_gb), 4);
                let status = if snap.cpu_percent < 40.0 {
                    Status::Success
                } else if snap.cpu_percent < 75.0 {
                    Status::Warning
                } else {
                    Status::Danger
                };
                Header {
                    label: format!("CPU {pct}% · RAM {ram_used}/{ram_total}G"),
                    status: Some(status),
                    ..Default::default()
                }
            }
        }
    }

    fn network_rates(&self) -> Option<(String, String)> {
        let snap = self.snapshot()?;
        Some((
            format_rate(snap.net_down_bps),
            format_rate(snap.net_up_bps),
        ))
    }

    fn tile_title(&self) -> String {
        match self.snapshot() {
            Some(snap) => format!(
                "CPU {:.0}% · RAM {:.1}/{:.0}G",
                snap.cpu_percent, snap.ram_used_gb, snap.ram_total_gb
            ),
            None => "System unavailable".into(),
        }
    }

    fn tile_subtitle(&self) -> String {
        match self.snapshot() {
            Some(snap) => format!(
                "↓ {}   ↑ {}",
                format_rate(snap.net_down_bps),
                format_rate(snap.net_up_bps)
            ),
            None => "--".into(),
        }
    }

    fn tile_status(&self) -> Status {
        self.header().status.unwrap_or(Status::Muted)
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![ActionSpec::enabled("refresh", "refresh", "Refresh now")]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        if action == "refresh" {
            self.trigger.store(true, Ordering::Relaxed);
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        vec![MenuEntry::new("Refresh now", "refresh")]
    }

    fn render_detail(&self, _cx: &mut Context<DockView>) -> AnyElement {
        let state = self.state.lock().ok();
        let samples: Vec<(Instant, f32, f32, f64)> = state
            .as_ref()
            .map(|s| s.history.iter().copied().collect())
            .unwrap_or_default();
        let peak = samples
            .iter()
            .map(|s| s.3)
            .fold(1024.0 * 100.0, f64::max);
        let cpu_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.1)).collect();
        let ram_samples: Vec<(Instant, f32)> = samples.iter().map(|s| (s.0, s.2)).collect();
        let net_samples: Vec<(Instant, f32)> = samples
            .iter()
            .map(|s| (s.0, (s.3 * 100.0 / peak) as f32))
            .collect();

        let labels = gpui::div()
            .flex()
            .gap(gpui::px(12.))
            .child(labels("CPU", color::ACCENT))
            .child(labels("RAM", color::WARNING))
            .child(labels("NET", color::SUCCESS));
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(2.))
            .child(labels)
            .child(widgets::chart(
                vec![
                    widgets::ChartSeries::new(cpu_samples, color::ACCENT),
                    widgets::ChartSeries::new(ram_samples, color::WARNING),
                    widgets::ChartSeries::new(net_samples, color::SUCCESS),
                ],
                52.0,
            ))
            .into_any_element()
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

fn labels(name: &'static str, tint: gpui::Rgba) -> AnyElement {
    gpui::div()
        .text_size(gpui::px(9.))
        .text_color(tint)
        .child(name)
        .into_any_element()
}
