use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString};
use crate::model::DeviceBattery;
use crate::plugin::{ActionSpec, Header, Plugin, Status};
use crate::plugins::battray_providers::DevicePoller;
use crate::window::DockView;

struct BatteryState {
    snapshot: Option<Vec<DeviceBattery>>,
}

pub struct BatteryPlugin {
    state: Arc<std::sync::Mutex<BatteryState>>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl BatteryPlugin {
    pub fn new() -> Self {
        let state = Arc::new(std::sync::Mutex::new(BatteryState {
            snapshot: None,
        }));
        let stop = Arc::new(AtomicBool::new(false));

        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);

        let join = thread::Builder::new()
            .name("battery-poller".into())
            .spawn(move || {
                let mut poller = DevicePoller::default();
                let interval = Duration::from_secs(15);
                while !thread_stop.load(Ordering::Relaxed) {
                    let start = Instant::now();
                    let devices = poller.poll_all();

                    if let Ok(mut state) = thread_state.lock() {
                        state.snapshot = Some(devices);
                    }

                    let elapsed = start.elapsed();
                    if elapsed < interval {
                        thread::sleep(interval - elapsed);
                    }
                }
            })
            .ok();

        Self { state, stop, join }
    }

    fn snapshot(&self) -> Option<Vec<DeviceBattery>> {
        self.state
            .lock()
            .ok()
            .map(|s| s.snapshot.clone().unwrap_or_default())
    }
}

impl Plugin for BatteryPlugin {
    fn id(&self) -> &'static str {
        "battery"
    }

    fn name(&self) -> &'static str {
        "Battery"
    }

    fn icon(&self) -> &'static str {
        "battery"
    }

    fn priority(&self) -> i32 {
        20
    }

    fn header(&self) -> Header {
        let devices = self.snapshot();
        match devices.as_ref() {
            None => Header {
                label: "Battery -".into(),
                status: Some(Status::Muted),
                ..Default::default()
            },
            Some(devs) => {
                let lowest = devs.iter().filter_map(|d| d.percent).min();
                match lowest {
                    None => Header {
                        label: "Battery -".into(),
                        status: Some(Status::Muted),
                        ..Default::default()
                    },
                    Some(pct) => {
                        let status = if pct < 20 {
                            Status::Danger
                        } else if pct < 40 {
                            Status::Warning
                        } else {
                            Status::Success
                        };
                        Header {
                            label: format!("Battery {pct}%"),
                            status: Some(status),
                            subtext: format!(
                                "{} device{}",
                                devs.len(),
                                if devs.len() == 1 { "" } else { "s" }
                            ),
                            ..Default::default()
                        }
                    }
                }
            }
        }
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![ActionSpec::enabled("refresh", "\u{21BB}", "Refresh devices")]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        if action == "refresh" {
            let mut poller = DevicePoller::default();
            let devices = poller.poll_all();
            if let Ok(mut state) = self.state.lock() {
                state.snapshot = Some(devices);
            }
        }
    }

    fn tile_title(&self) -> String {
        match self.snapshot() {
            Some(devs) if !devs.is_empty() => {
                let names: Vec<&str> = devs.iter().map(|d| d.name.as_str()).collect();
                if names.len() == 1 {
                    names[0].to_string()
                } else {
                    format!("{} devices", names.len())
                }
            }
            _ => "No battery devices".into(),
        }
    }

    fn tile_subtitle(&self) -> String {
        match self.snapshot() {
            Some(devs) => {
                let lowest = devs.iter().filter_map(|d| d.percent).min();
                match lowest {
                    Some(pct) => format!("Lowest {pct}%"),
                    None => "--".into(),
                }
            }
            None => "--".into(),
        }
    }

    fn render_detail(&self, _cx: &mut Context<DockView>) -> AnyElement {
        let devices = self.snapshot().unwrap_or_default();
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(8.))
            .children(
                devices
                    .into_iter()
                    .map(|d| {
                        let pct_str = d
                            .percent
                            .map_or_else(|| "--".to_string(), |p| format!("{p}%"));
                        let status_label = d.status.label();
                        let conn_label = d.connection.label();

                        let row = gpui::div()
                            .flex()
                            .flex_col()
                            .gap(gpui::px(4.))
                            .child(
                                gpui::div()
                                    .flex()
                                    .justify_between()
                                    .child(SharedString::from(d.name))
                                    .child(
                                        gpui::div()
                                            .flex()
                                            .gap(gpui::px(8.))
                                            .child(SharedString::from(format!(
                                                "{pct_str}  {status_label}  {conn_label}"
                                            ))),
                                    )
                                    .into_any_element(),
                            )
                            .child(sparkline(&d.history_points));

                        row.into_any_element()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        240.0
    }

    fn dispose(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Render a mini sparkline graph from up to 12 percentage samples.
fn sparkline(points: &[u8]) -> AnyElement {
    if points.is_empty() {
        return gpui::div().child(SharedString::from("no history")).into_any_element();
    }

    let max_pct = points.iter().max().copied().unwrap_or(100).max(1);
    let bar_count = points.len().min(12);

    let bars: Vec<AnyElement> = points
        .iter()
        .rev()
        .take(bar_count)
        .rev()
        .enumerate()
        .map(|(i, &p)| {
            let height = if max_pct > 0 {
                (p as f32 / max_pct as f32).clamp(0.1, 1.0) * 40.0
            } else {
                4.0
            };
            let color = if p >= 60 {
                crate::theme::color::SUCCESS()
            } else if p >= 30 {
                crate::theme::color::WARNING()
            } else {
                crate::theme::color::DANGER()
            };
            gpui::div()
                .flex()
                .items_end()
                .gap(gpui::px(2.))
                .child(
                    gpui::div()
                        .w(gpui::px(6.))
                        .h(gpui::px(height))
                        .bg(color)
                        .into_any_element(),
                )
                .child(
                    gpui::div()
                        .text_size(gpui::px(9.))
                        .child(SharedString::from(format!("{p}")))
                        .into_any_element(),
                )
                .into_any_element()
        })
        .collect();

    gpui::div()
        .flex()
        .flex_col()
        .gap(gpui::px(4.))
        .child(SharedString::from("History"))
        .child(
            gpui::div()
                .flex()
                .gap(gpui::px(2.))
                .items_end()
                .children(bars)
                .into_any_element(),
        )
        .into_any_element()
}
