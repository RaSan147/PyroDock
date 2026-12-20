use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Rgba, SharedString, WeakEntity, div, fill, MouseMoveEvent, PathBuilder, point, px, quad, rgba, size, transparent_black};
use crate::model::{ChargeStatus, ConnectionType, DeviceBattery};
use crate::plugin::{ActionSpec, Header, Plugin, Status};
use crate::plugins::battray_providers::DevicePoller;
use crate::theme::{color, font};
use crate::widgets::icon_box;
use crate::window::DockView;

use tokio::runtime::Handle;

const MAX_SAMPLES: usize = 40;

type Sample = (Instant, f32, SystemTime);

#[derive(Clone)]
struct DeviceHistory {
    samples: VecDeque<Sample>,
}

struct BatteryState {
    snapshot: Option<Vec<DeviceBattery>>,
    history: HashMap<String, DeviceHistory>,
}

pub struct BatteryPlugin {
    state: Arc<std::sync::Mutex<BatteryState>>,
    stop: Arc<AtomicBool>,
    runtime: Handle,
    join: Option<tokio::task::JoinHandle<()>>,
}

impl BatteryPlugin {
    pub fn new(runtime: &Handle) -> Self {
        let state = Arc::new(std::sync::Mutex::new(BatteryState {
            snapshot: None,
            history: HashMap::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let runtime = runtime.clone();

        let state_task = Arc::clone(&state);
        let stop_task = Arc::clone(&stop);

        let join = runtime.spawn(async move {
            let mut poller = DevicePoller::default();
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            while !stop_task.load(Ordering::Relaxed) {
                interval.tick().await;
                let devices = poller.poll_all_async().await;

                if let Ok(mut state_guard) = state_task.lock() {
                    state_guard.snapshot = Some(devices.clone());
                    let now = Instant::now();
                    let wall = SystemTime::now();
                    for dev in &devices {
                        if let Some(pct) = dev.percent {
                            let entry = state_guard
                                .history
                                .entry(dev.id.clone())
                                .or_insert_with(|| DeviceHistory {
                                    samples: VecDeque::new(),
                                });
                            entry.samples.push_back((now, pct as f32, wall));
                            while entry.samples.len() > MAX_SAMPLES {
                                entry.samples.pop_front();
                            }
                        }
                    }
                }
            }
        });

        Self {
            state,
            stop,
            runtime,
            join: Some(join),
        }
    }

    fn snapshot(&self) -> Option<Vec<DeviceBattery>> {
        self.state
            .lock()
            .ok()
            .map(|s| s.snapshot.clone().unwrap_or_default())
    }

    fn state_locked(&self) -> Option<(Vec<DeviceBattery>, HashMap<String, DeviceHistory>)> {
        self.state
            .lock()
            .ok()
            .map(|s| (s.snapshot.clone().unwrap_or_default(), s.history.clone()))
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
        vec![ActionSpec::enabled("refresh", "refresh", "Refresh devices")]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        if action == "refresh" {
            let state = Arc::clone(&self.state);
            let runtime = self.runtime.clone();
            runtime.spawn(async move {
                let mut poller = DevicePoller::default();
                let devices = poller.poll_all_async().await;
                if let Ok(mut state_guard) = state.lock() {
                    state_guard.snapshot = Some(devices.clone());
                    let now = Instant::now();
                    let wall = SystemTime::now();
                    for dev in &devices {
                        if let Some(pct) = dev.percent {
                            let entry = state_guard
                                .history
                                .entry(dev.id.clone())
                                .or_insert_with(|| DeviceHistory {
                                    samples: VecDeque::new(),
                                });
                            entry.samples.push_back((now, pct as f32, wall));
                            while entry.samples.len() > MAX_SAMPLES {
                                entry.samples.pop_front();
                            }
                        }
                    }
                }
            });
        }
    }

    fn tile_title(&self) -> String {
        match self.snapshot() {
            Some(devs) if !devs.is_empty() => "Battery".into(),
            _ => "No battery devices".into(),
        }
    }

    fn tile_subtitle(&self) -> String {
        match self.snapshot() {
            Some(devs) if !devs.is_empty() => {
                let lowest = devs.iter().filter_map(|d| d.percent).min();
                if devs.len() == 1 {
                    if let Some(name) = devs.first().map(|d| d.name.as_str()) {
                        match lowest {
                            Some(pct) => format!("{name} · {pct}%"),
                            None => name.into(),
                        }
                    } else {
                        "--".into()
                    }
                } else {
                    match lowest {
                        Some(pct) => format!("{} devices · lowest {pct}%", devs.len()),
                        None => format!("{} devices", devs.len()),
                    }
                }
            }
            _ => "--".into(),
        }
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let Some((devices, history)) = self.state_locked() else {
            return div().child(SharedString::from("No battery devices")).into_any_element();
        };

        if devices.is_empty() {
            return div().child(SharedString::from("No battery devices")).into_any_element();
        }

        let weak = cx.weak_entity();

        div()
            .flex()
            .flex_col()
            .gap(gpui::px(10.))
            .children(
                devices
                    .into_iter()
                    .map(|d| {
                        let samples: Vec<Sample> = history
                            .get(&d.id)
                            .map(|h| h.samples.iter().copied().collect())
                            .unwrap_or_default();
                        let hover = std::rc::Rc::new(std::cell::RefCell::new(None::<(f32, f32)>));
                        let pct_str = d
                            .percent
                            .map_or_else(|| "--".to_string(), |p| format!("{p}%"));
                        let status_label = d.status.label();
                        let conn_label = d.connection.label();
                        let bluetooth = d.connection == ConnectionType::Bluetooth;

                        let header = gpui::div()
                            .flex()
                            .items_center()
                            .gap(if bluetooth { gpui::px(6.) } else { gpui::px(8.) })
                            .child(icon_box(d.kind.icon(), status_color(d.status)))
                            .child(
                                gpui::div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .child(
                                        gpui::div()
                                            .text_size(if bluetooth {
                                                gpui::px(9.)
                                            } else {
                                                gpui::px(10.5)
                                            })
                                            .font_family(font::FAMILY())
                                            .font_weight(font::TITLE_WEIGHT())
                                            .text_color(color::TEXT_PRIMARY())
                                            .child(SharedString::from(d.name)),
                                    )
                                    .child(
                                        gpui::div()
                                            .text_size(gpui::px(9.))
                                            .font_family(font::FAMILY())
                                            .text_color(color::TEXT_SECONDARY())
                                            .child(SharedString::from(format!(
                                                "{pct_str}  ·  {status_label}  ·  {conn_label}"
                                            ))),
                                    ),
                            );

                        let chart = device_chart(samples, weak.clone(), hover, bluetooth);

                        gpui::div()
                            .flex()
                            .flex_col()
                            .gap(gpui::px(6.))
                            .child(header)
                            .child(chart)
                            .into_any_element()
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
            join.abort();
        }
    }
}

/// hh:mm wall-clock label for a sample instant, without a chrono dependency.
fn hhmm(st: SystemTime) -> String {
    let dur = st.duration_since(UNIX_EPOCH).unwrap_or_default();
    let s = dur.as_secs();
    let h = (s / 3600) % 24;
    let m = (s / 60) % 60;
    format!("{h:02}:{m:02}")
}

fn status_color(status: ChargeStatus) -> Rgba {
    match status {
        ChargeStatus::Charging | ChargeStatus::Full => color::SUCCESS(),
        ChargeStatus::Discharging => color::WARNING(),
        ChargeStatus::Sleeping | ChargeStatus::Disconnected | ChargeStatus::Paused | ChargeStatus::Unknown => color::TEXT_MUTED(),
    }
}

/// Time-based line graph of one device's percent history with a hover tooltip
/// showing time + percent. Reuses the same drawing approach as `widgets::chart`.
fn device_chart(samples: Vec<Sample>, weak: WeakEntity<DockView>, hover: std::rc::Rc<std::cell::RefCell<Option<(f32, f32)>>>, compact: bool) -> AnyElement {
    let height = if compact { 56.0 } else { 72.0 };
    let samples = std::sync::Arc::new(samples);

    div()
        .h(px(height))
        .w_full()
        .child(
            gpui::canvas(
                move |_, _, _| (),
                move |bounds, _, window, app| {
                    let left = bounds.origin.x + px(2.);
                    let right = bounds.origin.x + bounds.size.width - px(2.);
                    let top = bounds.origin.y + px(2.);
                    let bottom = bounds.origin.y + bounds.size.height - px(2.);
                    let width = f32::from(right - left).max(1.0);
                    let hgt = f32::from(bottom - top).max(1.0);

                    if samples.is_empty() {
                        window.paint_quad(fill(
                            Bounds::new(point(left, top), size(px(width), px(hgt))),
                            rgba(0xffffff1a),
                        ));
                        return;
                    }

                    let first = samples.first().unwrap();
                    let last = samples.last().unwrap();
                    let span = (last.0 - first.0).as_secs_f32().max(0.001);

                    // Grid lines at 0/50/100 percent.
                    for pct in [0.0_f32, 50.0, 100.0] {
                        let y = bottom - px(hgt * (pct / 100.0));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(left, y),
                                size(px(width), px(1.)),
                            ),
                            color::GRID_LINE(),
                        ));
                    }

                    let to_x = |at: Instant| left + px(width * (at - first.0).as_secs_f32() / span);
                    let to_y = |pct: f32| bottom - px(hgt * (pct.clamp(0.0, 100.0) / 100.0));

                    let mut pts: Vec<(gpui::Point<gpui::Pixels>, f32, SystemTime)> = Vec::new();
                    for &(at, pct, wall) in samples.iter() {
                        pts.push((gpui::Point::new(to_x(at), to_y(pct)), pct, wall));
                    }

                    // Line path.
                    let mut builder = PathBuilder::stroke(px(1.6));
                    if let Some(&(first_pt, _, _)) = pts.first() {
                        builder.move_to(first_pt);
                        for &(pt, _, _) in pts.iter().skip(1) {
                            builder.line_to(pt);
                        }
                    }
                    if let Ok(p) = builder.build() {
                        window.paint_path(p, color::ACCENT());
                    }

                    // Points + optional hover tooltip.
                    let hover_pos = *hover.borrow();
                    let mut nearest: Option<usize> = None;
                    let mut nearest_dist = f32::INFINITY;
                    if let Some((mx, my)) = hover_pos {
                        for (i, &(pt, pct, _)) in pts.iter().enumerate() {
                            let dx = mx - f32::from(pt.x);
                            let dy = my - f32::from(pt.y);
                            let dist = (dx * dx + dy * dy).sqrt();
                            if dist < nearest_dist {
                                nearest_dist = dist;
                                nearest = Some(i);
                            }
                        }
                    }

                    for (i, &(pt, pct, wall)) in pts.iter().enumerate() {
                        let is_hover = nearest.map_or(false, |n| n == i && nearest_dist < 14.0);
                        let dot_color = if pct >= 60.0 {
                            color::SUCCESS()
                        } else if pct >= 30.0 {
                            color::WARNING()
                        } else {
                            color::DANGER()
                        };
                        window.paint_quad(quad(
                            Bounds::new(
                                point(pt.x - px(3.), pt.y - px(3.)),
                                size(px(6.), px(6.)),
                            ),
                            px(3.),
                            dot_color,
                            px(0.),
                            transparent_black(),
                            Default::default(),
                        ));
                        if is_hover {
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(pt.x - px(4.), pt.y - px(4.)),
                                    size(px(8.), px(8.)),
                                ),
                                px(4.),
                                color::DOT(),
                                px(0.),
                                transparent_black(),
                                Default::default(),
                            ));
                            let tip = format!("{}  {}%", hhmm(wall), pct as u8);
                            let run = gpui::TextRun {
                                len: tip.len(),
                                font: gpui::Font {
                                    weight: font::TITLE_WEIGHT(),
                                    ..gpui::font(font::FAMILY())
                                },
                                color: color::TEXT_PRIMARY().into(),
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let line = window.text_system().shape_line(
                                SharedString::from(tip),
                                font::TITLE_SIZE(),
                                &[run],
                                None,
                            );
                            let tip_w = f32::from(line.width());
                            let tip_h = f32::from(font::TITLE_SIZE());
                            let pad = f32::from(px(6.));
                            let box_w = tip_w + pad * 2.;
                            let box_h = tip_h + f32::from(px(4.));
                            let mut tx = f32::from(pt.x) - box_w / 2.;
                            let mut ty = f32::from(pt.y) - box_h - f32::from(px(8.));
                            let max_x =
                                f32::from(bounds.origin.x + bounds.size.width) - box_w - f32::from(px(4.));
                            let max_y =
                                f32::from(bounds.origin.y + bounds.size.height) - box_h - f32::from(px(2.));
                            tx = tx.clamp(f32::from(bounds.origin.x) + f32::from(px(4.)), max_x);
                            ty = ty.clamp(f32::from(bounds.origin.y) + f32::from(px(2.)), max_y);
                            window.paint_quad(quad(
                                Bounds::new(point(px(tx), px(ty)), size(px(box_w), px(box_h))),
                                px(5.),
                                color::ROOT_BG(),
                                px(1.),
                                color::TILE_BORDER(),
                                Default::default(),
                            ));
                            let _ = line.paint(
                                point(
                                    px(tx + pad),
                                    px(ty + f32::from(px(2.))),
                                ),
                                font::TITLE_SIZE(),
                                gpui::TextAlign::Left,
                                None,
                                window,
                                app,
                            );
                        }
                    }

                    let hover_inner = hover.clone();
                    let weak_inner = weak.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, _phase, _window, app| {
                        if bounds.contains(&event.position) {
                            let mx = f32::from(event.position.x - bounds.origin.x);
                            let my = f32::from(event.position.y - bounds.origin.y);
                            *hover_inner.borrow_mut() = Some((mx, my));
                            weak_inner.update(app, |_dock, cx| cx.notify()).ok();
                        } else {
                            *hover_inner.borrow_mut() = None;
                            weak_inner.update(app, |_dock, cx| cx.notify()).ok();
                        }
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}
