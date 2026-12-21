use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Pixels, Rgba, SharedString, WeakEntity, Window, div, fill,
    PathBuilder, point, px, quad, rgba, size, transparent_black,
};
use crate::history::BatteryHistory;
use crate::model::{ChargeStatus, ConnectionType, DeviceBattery};
use crate::plugin::{ActionSpec, Header, Plugin, Status};
use crate::plugins::battray_providers::DevicePoller;
use crate::theme::{color, font};
use crate::widgets::icon_box;
use crate::window::DockView;

use tokio::runtime::Handle;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(15);
const CHART_HEIGHT: f32 = 72.0;
const DETAIL_HEIGHT: f32 = 240.0;
const MAX_GAP: Duration = Duration::from_secs(45);
const CHART_SPAN_DEFAULT: Duration = Duration::from_secs(24 * 3600); // 24 hours default view

type ChartSample = (SystemTime, f32);

#[derive(Clone, Default)]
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
}

pub struct BatteryPlugin {
    state: Arc<std::sync::Mutex<BatteryState>>,
    history: Arc<std::sync::Mutex<BatteryHistory>>,
    history_path: PathBuf,
    ui: Arc<std::sync::Mutex<UiState>>,
    stop: Arc<AtomicBool>,
    runtime: Handle,
    join: Option<tokio::task::JoinHandle<()>>,
    poller: Arc<tokio::sync::Mutex<DevicePoller>>,
}

impl BatteryPlugin {
    pub fn new(runtime: &Handle, history_path: PathBuf) -> Self {
        let state = Arc::new(std::sync::Mutex::new(BatteryState {
            snapshot: None,
        }));
        let history = Arc::new(std::sync::Mutex::new(BatteryHistory::load(&history_path)));
        let ui = Arc::new(std::sync::Mutex::new(UiState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let runtime = runtime.clone();
        let poller = Arc::new(tokio::sync::Mutex::new(DevicePoller::default()));

        let state_task = Arc::clone(&state);
        let history_task = Arc::clone(&history);
        let path_task = history_path.clone();
        let stop_task = Arc::clone(&stop);
        let poller_task = Arc::clone(&poller);

        let join = runtime.spawn(async move {
            let mut interval = tokio::time::interval(SAMPLE_INTERVAL);
            while !stop_task.load(Ordering::Relaxed) {
                interval.tick().await;
                let devices = {
                    let mut p = poller_task.lock().await;
                    p.poll_all_async().await
                };
                let now = Instant::now();

                if let Ok(mut state_guard) = state_task.lock() {
                    state_guard.snapshot = Some(devices.clone());
                }
                if let Ok(mut hist) = history_task.lock() {
                    record_samples(&mut hist, &devices, now);
                    let _ = hist.save(&path_task);
                }
            }
        });

        Self {
            state,
            history,
            history_path,
            ui,
            stop,
            runtime,
            join: Some(join),
            poller,
        }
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
        vec![ActionSpec::enabled("refresh", "refresh", "Refresh devices")]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        if action == "refresh" {
            let state = Arc::clone(&self.state);
            let history = Arc::clone(&self.history);
            let path = self.history_path.clone();
            let runtime = self.runtime.clone();
            let poller = Arc::clone(&self.poller);
            runtime.spawn(async move {
                let devices = {
                    let mut p = poller.lock().await;
                    p.poll_all_async().await
                };
                let now = Instant::now();
                if let Ok(mut state_guard) = state.lock() {
                    state_guard.snapshot = Some(devices.clone());
                }
                if let Ok(mut hist) = history.lock() {
                    record_samples(&mut hist, &devices, now);
                    let _ = hist.save(&path);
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
        let devices = match self.snapshot() {
            Some(d) if !d.is_empty() => d,
            _ => {
                return empty_state(
                    "No battery devices",
                    "Connect a Bluetooth or USB device, or enable the battery provider, to see its charge history.",
                );
            }
        };

        let history = self.history.lock().ok();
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
                        let samples: Vec<ChartSample> = history
                            .as_ref()
                            .and_then(|h| h.samples_for(&d.id))
                            .map(|v| {
                                v.iter()
                                    .map(|(t, p)| (epoch_to_system(*t), *p as f32))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let pct_str = d
                            .percent
                            .map_or_else(|| "--".to_string(), |p| format!("{p}%"));
                        let status_label = match d.status {
                            ChargeStatus::Unknown => String::new(),
                            other => other.label().to_string(),
                        };
                        let status_prefix = if status_label.is_empty() {
                            String::new()
                        } else {
                            format!("{status_label}  ·  ")
                        };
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
                                                "{pct_str}  ·  {status_prefix}{conn_label}"
                                            ))),
                                    ),
                            );

                        let chart =
                            device_chart(samples, d.id.clone(), weak.clone(), ui.clone());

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
        DETAIL_HEIGHT
    }

    fn dispose(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            join.abort();
        }
        if let Ok(hist) = self.history.lock() {
            let _ = hist.save(&self.history_path);
        }
    }
}

fn record_samples(
    history: &mut BatteryHistory,
    devices: &[DeviceBattery],
    now: Instant,
) {
    let stale_before = now.checked_sub(MAX_GAP);
    for dev in devices {
        if matches!(dev.status, ChargeStatus::Disconnected | ChargeStatus::Sleeping) {
            continue;
        }
        let Some(pct) = dev.percent else {
            continue;
        };
        if let Some(before) = stale_before {
            if dev.last_seen < before {
                continue;
            }
        }
        history.push_sample(&dev.id, pct);
    }
}

/// Wall-clock time label for a sample: HH:MM today, or HH:MM (Nd ago) for older days.
fn format_sample_time(st: SystemTime) -> String {
    let dur = st.duration_since(UNIX_EPOCH).unwrap_or_default();
    let total_secs = dur.as_secs();
    let secs_in_day = total_secs % 86400;
    let h = secs_in_day / 3600;
    let m = (secs_in_day % 3600) / 60;
    let today = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400;
    let sample_day = total_secs / 86400;
    if sample_day == today {
        format!("{h:02}:{m:02}")
    } else if sample_day < today {
        format!("{h:02}:{m:02} ({}d ago)", today - sample_day)
    } else {
        format!("{h:02}:{m:02}")
    }
}

fn status_color(status: ChargeStatus) -> Rgba {
    match status {
        ChargeStatus::Charging | ChargeStatus::Full => color::SUCCESS(),
        ChargeStatus::Discharging => color::WARNING(),
        ChargeStatus::Sleeping | ChargeStatus::Disconnected | ChargeStatus::Paused | ChargeStatus::Unknown => {
            color::TEXT_MUTED()
        }
    }
}

fn split_time_segments(
    samples: &[(SystemTime, f32)],
    max_gap: Duration,
) -> Vec<&[(SystemTime, f32)]> {
    let mut segments: Vec<&[(SystemTime, f32)]> = Vec::new();
    if samples.is_empty() {
        return segments;
    }
    let mut start = 0;
    for i in 1..samples.len() {
        if dur_since(samples[i].0, samples[i - 1].0) > max_gap {
            segments.push(&samples[start..i]);
            start = i;
        }
    }
    segments.push(&samples[start..]);
    segments
}

fn segment_end(seg: &[(SystemTime, f32)], now: SystemTime, is_last: bool) -> SystemTime {
    let last = seg.last().map(|(t, _)| *t).unwrap_or(now);
    if is_last && dur_since(now, last) <= MAX_GAP {
        now
    } else {
        last
    }
}

fn draw_battery_chart(
    samples: &[(SystemTime, f32)],
    bounds: Bounds<Pixels>,
    span: Duration,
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

    let now = SystemTime::now();
    let start = sat_sub_sys(now, span);

    let visible: Vec<(SystemTime, f32)> = samples
        .iter()
        .copied()
        .filter(|(t, _)| *t >= start && *t <= now)
        .collect();

    for pct in [0.0_f32, 50.0, 100.0] {
        let y = bottom - px(height * (pct / 100.0));
        window.paint_quad(fill(
            Bounds::new(point(left, y), size(px(width), px(1.))),
            color::GRID_LINE(),
        ));
    }

    if visible.is_empty() {
        window.paint_quad(fill(
            Bounds::new(point(left, top), size(px(width), px(height))),
            rgba(0xffffff10),
        ));
        let msg = if samples.is_empty() {
            "No battery data".to_string()
        } else {
            "Collecting history…".to_string()
        };
        draw_centered_text(window, app, &msg, bounds, color::TEXT_MUTED());
        return;
    }

    let span_secs = span.as_secs_f32().max(1.0);
    let to_x = |at: SystemTime| {
        let secs = dur_since(at, start).as_secs_f32();
        let ratio = (secs / span_secs).clamp(0.0, 1.0);
        left + px(width * ratio)
    };
    let to_y = |pct: f32| bottom - px(height * (pct.clamp(0.0, 100.0) / 100.0));

    let segments = split_time_segments(&visible, MAX_GAP);

    for segment in &segments {
        let color = sample_color(segment.last().map(|(_, p)| *p).unwrap_or(50.0));
        if segment.len() == 1 {
            let (at, pct) = segment[0];
            let pt = point(to_x(at), to_y(pct));
            window.paint_quad(quad(
                Bounds::new(point(pt.x - px(3.), pt.y - px(3.)), size(px(6.), px(6.))),
                px(3.),
                color,
                px(0.),
                transparent_black(),
                Default::default(),
            ));
            continue;
        }

        let mut builder = PathBuilder::stroke(px(2.0));
        builder.move_to(point(to_x(segment[0].0), to_y(segment[0].1)));
        for sample in segment.iter().skip(1) {
            builder.line_to(point(to_x(sample.0), to_y(sample.1)));
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }

        for (at, pct) in segment.iter() {
            let pt = point(to_x(*at), to_y(*pct));
            window.paint_quad(quad(
                Bounds::new(point(pt.x - px(2.), pt.y - px(2.)), size(px(4.), px(4.))),
                px(2.),
                sample_color(*pct),
                px(0.),
                transparent_black(),
                Default::default(),
            ));
        }
    }

    if let Some(last_segment) = segments.last() {
        let last = last_segment.last().expect("segments are non-empty");
        let color = sample_color(last.1);
        let end = segment_end(last_segment, now, true);
        if f32::from(to_x(last.0)) < f32::from(to_x(end)) {
            let mut tail = PathBuilder::stroke(px(2.0));
            tail.move_to(point(to_x(last.0), to_y(last.1)));
            tail.line_to(point(to_x(end), to_y(last.1)));
            if let Ok(path) = tail.build() {
                window.paint_path(path, color);
            }
        }
    }

    let Some((mx, my)) = hover else {
        return;
    };
    let left_local = f32::from(px(2.));
    let right_local = f32::from(bounds.size.width - px(2.));
    let top_local = f32::from(px(2.));
    let bottom_local = f32::from(bounds.size.height - px(2.));
    if mx < left_local || mx > right_local || my < top_local || my > bottom_local
    {
        return;
    }

    let span_secs = span.as_secs_f32().max(1.0);
    let ratio = ((mx - left_local) / width).clamp(0.0, 1.0);
    let target_secs = ratio * span_secs;
    let target = start
        .checked_add(Duration::from_secs_f32(target_secs))
        .unwrap_or(now);
    let target = target.min(now);

    let last_index = segments.len().saturating_sub(1);
    let Some((_, segment)) = segments
        .iter()
        .enumerate()
        .find(|(index, segment)| {
            let first = segment.first().map(|(t, _)| *t).unwrap_or(now);
            let end = segment_end(segment, now, *index == last_index);
            target >= first && target <= end
        })
    else {
        return;
    };
    let Some(&(at, pct)) = segment.iter().min_by_key(|(t, _)| {
        dur_since(*t, target)
            .max(dur_since(target, *t))
            .as_secs()
    }) else {
        return;
    };
    let pt = point(to_x(at), to_y(pct));

    let abs_mx = bounds.origin.x + px(mx);
    window.paint_quad(fill(
        Bounds::new(point(abs_mx, top), size(px(1.), px(height))),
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

    let tip = format!("{} · {}%", format_sample_time(at), pct as u8);
    let abs_cursor = (f32::from(bounds.origin.x) + mx, f32::from(bounds.origin.y) + my);
    draw_chart_tooltip(window, app, &tip, abs_cursor, bounds);
}

/// Time-based line graph of one device's percent history with a hover tooltip
/// showing time + percent. The X axis is a fixed time window (default 24h),
/// not the sample range. Up to 7 days of history is retained on disk.
fn device_chart(
    samples: Vec<ChartSample>,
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
                    draw_battery_chart(
                        &samples,
                        bounds,
                        CHART_SPAN_DEFAULT,
                        window,
                        app,
                        hover,
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

fn empty_state(title: &str, detail: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(DETAIL_HEIGHT))
        .child(icon_box("battery", color::TEXT_MUTED()))
        .child(
            div()
                .text_size(font::SUBTITLE_SIZE())
                .font_family(font::FAMILY())
                .text_color(color::TEXT_PRIMARY())
                .child(SharedString::from(title)),
        )
        .child(
            div()
                .text_size(font::SUBTITLE_SIZE())
                .font_family(font::FAMILY())
                .text_color(color::TEXT_MUTED())
                .child(SharedString::from(detail)),
        )
        .into_any_element()
}

/// Convert epoch seconds to SystemTime.
fn epoch_to_system(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64)
}

/// Saturating difference between two system times.
fn dur_since(a: SystemTime, b: SystemTime) -> Duration {
    a.duration_since(b).unwrap_or_default()
}

/// Subtract a duration from a system time, clamping at the epoch.
fn sat_sub_sys(a: SystemTime, d: Duration) -> SystemTime {
    a.checked_sub(d).unwrap_or(a)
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

fn sample_color(pct: f32) -> Rgba {
    if pct >= 60.0 {
        color::SUCCESS()
    } else if pct >= 30.0 {
        color::WARNING()
    } else {
        color::DANGER()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DeviceKind;

    #[test]
    fn record_samples_skips_disconnected_sleeping_and_stale() {
        let now = Instant::now();
        let now = Instant::now();
        let devices = vec![
            test_device("active", 50, ChargeStatus::Discharging, now),
            test_device("disconnected", 80, ChargeStatus::Disconnected, now),
            test_device("sleeping", 70, ChargeStatus::Sleeping, now),
            test_device(
                "stale",
                60,
                ChargeStatus::Discharging,
                now - MAX_GAP - Duration::from_secs(1),
            ),
        ];
        let mut history = BatteryHistory::default();
        record_samples(&mut history, &devices, now);
        assert_eq!(history.samples_for("active").map(|v| v.len()), Some(1));
        assert!(history.samples_for("disconnected").is_none());
        assert!(history.samples_for("sleeping").is_none());
        assert!(history.samples_for("stale").is_none());
    }

    #[test]
    fn time_segments_break_at_gaps() {
        let now = SystemTime::now();
        let samples: Vec<(SystemTime, f32)> = vec![
            (now - Duration::from_secs(200), 50.0),
            (now - Duration::from_secs(170), 60.0),
            (now - Duration::from_secs(110), 70.0),
            (now - Duration::from_secs(80), 80.0),
        ];
        let segments = split_time_segments(&samples, MAX_GAP);
        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].len(), 2);
        assert_eq!(segments[1].len(), 2);
    }

    fn test_device(
        id: &str,
        percent: u8,
        status: ChargeStatus,
        last_seen: Instant,
    ) -> DeviceBattery {
        DeviceBattery {
            id: id.to_string(),
            name: id.to_string(),
            kind: DeviceKind::Mouse,
            connection: ConnectionType::Internal,
            percent: Some(percent),
            status,
            container_id: None,
            eta_minutes: None,
            since_charge_mins: None,
            battery_parts: None,
            history_points: Vec::new(),
            last_seen,
        }
    }
}
