use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Pixels, Point, Rgba, SharedString, WeakEntity, Window, div, fill,
    PathBuilder, point, px, quad, rgba, size, transparent_black,
};
use crate::model::{ChargeStatus, ConnectionType, DeviceBattery};
use crate::plugin::{ActionSpec, Header, Plugin, Status};
use crate::plugins::battray_providers::DevicePoller;
use crate::theme::{color, font};
use crate::widgets::icon_box;
use crate::window::DockView;

use tokio::runtime::Handle;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(15);
const HISTORY_LEN: usize = 120;
const CHART_HEIGHT: f32 = 72.0;

type Sample = (Instant, f32, SystemTime);

#[derive(Clone, Default)]
struct DeviceHistory {
    samples: VecDeque<Sample>,
}

#[derive(Clone, Copy, Default)]
struct ChartUi {
    hover: Option<(f32, f32)>,
    geom: Option<Bounds<Pixels>>,
}

#[derive(Default)]
struct UiState {
    charts: HashMap<String, ChartUi>,
}

struct BatteryState {
    snapshot: Option<Vec<DeviceBattery>>,
    history: HashMap<String, DeviceHistory>,
}

pub struct BatteryPlugin {
    state: Arc<std::sync::Mutex<BatteryState>>,
    ui: Arc<std::sync::Mutex<UiState>>,
    stop: Arc<AtomicBool>,
    runtime: Handle,
    join: Option<tokio::task::JoinHandle<()>>,
}

fn record_samples(
    history: &mut HashMap<String, DeviceHistory>,
    devices: &[DeviceBattery],
    now: Instant,
    wall: SystemTime,
) {
    for dev in devices {
        let Some(pct) = dev.percent else {
            continue;
        };
        let entry = history.entry(dev.id.clone()).or_default();
        entry.samples.push_back((now, pct as f32, wall));
        while entry.samples.len() > HISTORY_LEN {
            entry.samples.pop_front();
        }
        let cutoff = now.checked_sub(Duration::from_secs(
            (HISTORY_LEN as u64 + 1) * SAMPLE_INTERVAL.as_secs(),
        ));
        if let Some(cutoff) = cutoff {
            while matches!(entry.samples.front(), Some((t, _, _)) if *t < cutoff) {
                entry.samples.pop_front();
            }
        }
    }
}

impl BatteryPlugin {
    pub fn new(runtime: &Handle) -> Self {
        let state = Arc::new(std::sync::Mutex::new(BatteryState {
            snapshot: None,
            history: HashMap::new(),
        }));
        let ui = Arc::new(std::sync::Mutex::new(UiState::default()));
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
                    record_samples(&mut state_guard.history, &devices, now, wall);
                }
            }
        });

        Self {
            state,
            ui,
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
                    state_guard.snapshot = Some(devices);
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
        let ui = self.ui.clone();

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

                        let chart = device_chart(samples, d.id.clone(), weak.clone(), ui.clone());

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

fn chart_span() -> Duration {
    SAMPLE_INTERVAL.saturating_mul((HISTORY_LEN - 1) as u32)
}

fn time_ratio(at: Instant, start: Instant, span: Duration) -> f32 {
    at.saturating_duration_since(start).as_secs_f32() / span.as_secs_f32()
}

fn nearest_sample_index(samples: &[Sample], target: Instant) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, (at, _, _)) in samples.iter().enumerate() {
        let distance = if *at >= target {
            at.duration_since(target).as_secs_f32()
        } else {
            target.duration_since(*at).as_secs_f32()
        };
        match best {
            Some((_, best_distance)) if distance >= best_distance => {}
            _ => best = Some((i, distance)),
        }
    }
    best.map(|(i, _)| i)
}

fn format_age(age: Duration) -> String {
    let secs = age.as_secs();
    if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else {
        format!("{}h {}m ago", secs / 3600, (secs % 3600) / 60)
    }
}

fn sample_color(pct: f32) -> Rgba {
    if pct >= 60.0 {
        color::SUCCESS()
    } else if pct >= 30.0 {
        color::WARNING()
    } else {
        color::DANGER()
    }
}

fn draw_centered_text(
    window: &mut Window,
    app: &mut App,
    text: &str,
    bounds: Bounds<Pixels>,
    color: Rgba,
) {
    let run = gpui::TextRun {
        len: text.len(),
        font: gpui::Font {
            weight: font::TITLE_WEIGHT(),
            ..gpui::font(font::FAMILY())
        },
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(text.to_string()), font::SUBTITLE_SIZE(), &[run], None);
    let width = f32::from(line.width());
    let height = f32::from(font::SUBTITLE_SIZE());
    let x = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - width) / 2.0;
    let y = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - height) / 2.0;
    let _ = line.paint(
        point(px(x), px(y)),
        font::SUBTITLE_SIZE(),
        gpui::TextAlign::Left,
        None,
        window,
        app,
    );
}

fn draw_chart_tooltip(
    window: &mut Window,
    app: &mut App,
    text: &str,
    cursor: (f32, f32),
    bounds: Bounds<Pixels>,
) {
    let run = gpui::TextRun {
        len: text.len(),
        font: gpui::Font {
            weight: font::TITLE_WEIGHT(),
            ..gpui::font(font::FAMILY())
        },
        color: color::TEXT_PRIMARY().into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(text.to_string()), font::TITLE_SIZE(), &[run], None);
    let text_w = f32::from(line.width());
    let text_h = f32::from(font::TITLE_SIZE());
    let pad = f32::from(px(6.));
    let box_w = text_w + pad * 2.0;
    let box_h = text_h + f32::from(px(4.));
    let min_x = f32::from(bounds.origin.x) + f32::from(px(4.));
    let max_x = f32::from(bounds.origin.x + bounds.size.width) - box_w - f32::from(px(4.));
    let min_y = f32::from(bounds.origin.y) + f32::from(px(4.));
    let max_y = f32::from(bounds.origin.y + bounds.size.height) - box_h - f32::from(px(4.));

    let mut tx = cursor.0 + 12.0;
    let mut ty = cursor.1 - box_h - 8.0;
    if tx + box_w > max_x {
        tx = cursor.0 - box_w - 12.0;
    }
    tx = tx.clamp(min_x, max_x);
    ty = ty.clamp(min_y, max_y);

    window.paint_quad(quad(
        Bounds::new(point(px(tx), px(ty)), size(px(box_w), px(box_h))),
        px(5.),
        color::ROOT_BG(),
        px(1.),
        color::TILE_BORDER(),
        Default::default(),
    ));
    let _ = line.paint(
        point(px(tx + pad), px(ty + f32::from(px(2.)))),
        font::TITLE_SIZE(),
        gpui::TextAlign::Left,
        None,
        window,
        app,
    );
}

fn draw_battery_chart(
    samples: &[Sample],
    bounds: Bounds<Pixels>,
    window: &mut Window,
    app: &mut App,
    hover: Option<(f32, f32)>,
) {
    let left = bounds.origin.x + px(2.);
    let right = bounds.origin.x + bounds.size.width - px(2.);
    let top = bounds.origin.y + px(2.);
    let bottom = bounds.origin.y + bounds.size.height - px(2.);
    let width = f32::from(right - left).max(1.0);
    let height = f32::from(bottom - top).max(1.0);

    let now = Instant::now();
    let now_wall = SystemTime::now();
    let span = chart_span();
    let start = now.checked_sub(span).unwrap_or(now);

    let visible: Vec<Sample> = samples
        .iter()
        .copied()
        .filter(|(at, _, _)| *at <= now && *at >= start)
        .collect();

    for pct in [0.0_f32, 50.0, 100.0] {
        let y = bottom - px(height * (pct / 100.0));
        window.paint_quad(fill(
            Bounds::new(point(left, y), size(px(width), px(1.))),
            color::GRID_LINE(),
        ));
    }

    if visible.len() < 2 {
        window.paint_quad(fill(
            Bounds::new(point(left, top), size(px(width), px(height))),
            rgba(0xffffff10),
        ));
        let msg = if visible.is_empty() {
            "No battery data".to_string()
        } else {
            format!(
                "Collecting history… · {} sample{}",
                visible.len(),
                if visible.len() == 1 { "" } else { "s" }
            )
        };
        draw_centered_text(window, app, &msg, bounds, color::TEXT_MUTED());
        return;
    }

    let to_x = |at: Instant| left + px(width * time_ratio(at, start, span));
    let to_y = |pct: f32| bottom - px(height * (pct.clamp(0.0, 100.0) / 100.0));

    let points: Vec<(Point<Pixels>, f32, SystemTime)> = visible
        .iter()
        .map(|(at, pct, wall)| (point(to_x(*at), to_y(*pct)), *pct, *wall))
        .collect();

    let mut builder = PathBuilder::stroke(px(1.6));
    if let Some(first) = points.first() {
        builder.move_to(first.0);
        for pt in points.iter().skip(1) {
            builder.line_to(pt.0);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color::ACCENT());
    }

    if let Some(last) = points.last() {
        let end_x = to_x(now);
        if f32::from(last.0.x) < f32::from(end_x) {
            let mut tail = PathBuilder::stroke(px(1.6));
            tail.move_to(last.0);
            tail.line_to(point(end_x, last.0.y));
            if let Ok(path) = tail.build() {
                window.paint_path(path, color::ACCENT());
            }
        }
    }

    let Some((mx, my)) = hover else {
        return;
    };
    if mx < f32::from(left) || mx > f32::from(right) || my < f32::from(top) || my > f32::from(bottom)
    {
        return;
    }

    let target = start
        + Duration::from_secs_f32(((mx - f32::from(left)) / width) * span.as_secs_f32());
    let target = target.clamp(start, now);
    let Some(idx) = nearest_sample_index(&visible, target) else {
        return;
    };
    let (pt, pct, wall) = points[idx];

    window.paint_quad(fill(
        Bounds::new(point(px(mx), top), size(px(1.), px(height))),
        rgba(0xffffff30),
    ));

    window.paint_quad(quad(
        Bounds::new(point(pt.x - px(3.), pt.y - px(3.)), size(px(6.), px(6.))),
        px(3.),
        sample_color(pct),
        px(0.),
        transparent_black(),
        Default::default(),
    ));

    let tip = format!(
        "{} · {}% · {}",
        hhmm(wall),
        pct as u8,
        format_age(
            now_wall
                .duration_since(wall)
                .unwrap_or_default()
        )
    );
    draw_chart_tooltip(window, app, &tip, (mx, my), bounds);
}

/// Time-based line graph of one device's percent history with a hover tooltip
/// showing time + percent. The X axis is a fixed time window, not the sample range.
fn device_chart(
    samples: Vec<Sample>,
    device_id: String,
    weak: WeakEntity<DockView>,
    ui: Arc<std::sync::Mutex<UiState>>,
) -> AnyElement {
    let height = CHART_HEIGHT;
    let samples = Arc::new(samples);

    let move_ui = ui.clone();
    let move_id = device_id.clone();
    let move_weak = weak.clone();
    let exit_ui = ui.clone();
    let exit_id = device_id.clone();
    let exit_weak = weak.clone();

    let prepaint_ui = ui.clone();
    let prepaint_id = device_id.clone();
    let paint_ui = ui.clone();
    let paint_id = device_id.clone();

    div()
        .h(px(height))
        .w_full()
        .on_mouse_move(move |event, _window, app| {
            let geom = move_ui
                .lock()
                .ok()
                .and_then(|g| g.charts.get(&move_id).and_then(|c| c.geom));
            let Some(geom) = geom else {
                return;
            };
            let inside = geom.contains(&event.position);
            let local = (
                f32::from(event.position.x - geom.origin.x),
                f32::from(event.position.y - geom.origin.y),
            );
            if let Ok(mut g) = move_ui.lock() {
                if let Some(chart) = g.charts.get_mut(&move_id) {
                    chart.hover = if inside { Some(local) } else { None };
                }
            }
            move_weak.update(app, |_dock, cx| cx.notify()).ok();
        })
        .on_mouse_exit(move |_event, _window, app| {
            if let Ok(mut g) = exit_ui.lock() {
                if let Some(chart) = g.charts.get_mut(&exit_id) {
                    chart.hover = None;
                }
            }
            exit_weak.update(app, |_dock, cx| cx.notify()).ok();
        })
        .child(
            gpui::canvas(
                move |bounds, _, _| {
                    if let Ok(mut g) = prepaint_ui.lock() {
                        g.charts
                            .entry(prepaint_id.clone())
                            .or_default()
                            .geom = Some(bounds);
                    }
                },
                move |bounds, _, window, app| {
                    let hover = paint_ui
                        .lock()
                        .ok()
                        .and_then(|g| g.charts.get(&paint_id).and_then(|c| c.hover));
                    draw_battery_chart(&samples, bounds, window, app, hover);
                },
            )
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_span_is_fixed_time() {
        assert_eq!(chart_span(), Duration::from_secs((HISTORY_LEN - 1) as u64 * 15));
    }

    #[test]
    fn sample_position_uses_absolute_time() {
        let start = Instant::now();
        let span = chart_span();
        let early = start + SAMPLE_INTERVAL;
        let late = start + span - SAMPLE_INTERVAL;
        assert!(time_ratio(early, start, span) < 0.01);
        assert!(time_ratio(late, start, span) > 0.99);
    }

    #[test]
    fn nearest_sample_uses_time_not_index() {
        let now = Instant::now();
        let samples = vec![
            (now - Duration::from_secs(100), 10.0, SystemTime::UNIX_EPOCH),
            (now - Duration::from_secs(10), 90.0, SystemTime::UNIX_EPOCH),
        ];
        assert_eq!(
            nearest_sample_index(&samples, now - Duration::from_secs(12)),
            Some(1)
        );
        assert_eq!(
            nearest_sample_index(&samples, now - Duration::from_secs(90)),
            Some(0)
        );
    }
}
