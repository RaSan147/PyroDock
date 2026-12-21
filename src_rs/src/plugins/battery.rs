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

// ---------------------------------------------------------------------------
// Standards
// ---------------------------------------------------------------------------

const SAMPLE_INTERVAL: Duration = Duration::from_secs(15);
const CHART_HEIGHT: f32 = 76.0;
const DETAIL_HEIGHT: f32 = 244.0;

/// A live device's `last_seen` is stale after this long.
const STALE_AFTER: Duration = Duration::from_secs(45);

/// Gap policy for chart continuity.
const SOLID_GAP: Duration = Duration::from_secs(45 * 60); // heartbeat jitter / sleep blip
const BRIDGE_GAP: Duration = Duration::from_secs(2 * 3600); // max dashed bridge; > 2h = offline
// Anything > BRIDGE_GAP is a hard outage: break line + shade band.

const MIN_CHART_SPAN: Duration = Duration::from_secs(30 * 60);
const MAX_CHART_SPAN: Duration = Duration::from_secs(24 * 3600);

/// Fixed pixel width reserved for a hard outage (> BRIDGE_GAP).
const HARD_GAP_PX: f32 = 18.0;

/// Maximum hover snap distance in pixels.
const HOVER_SNAP_PX: f32 = 16.0;

/// Battery health bands — single source of truth.
pub const PCT_DANGER_MAX: u8 = 20;
pub const PCT_WARNING_MAX: u8 = 40;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Danger,
    Warning,
    Good,
}

pub fn band_for_pct(pct: f32) -> Band {
    if pct <= PCT_DANGER_MAX as f32 {
        Band::Danger
    } else if pct <= PCT_WARNING_MAX as f32 {
        Band::Warning
    } else {
        Band::Good
    }
}

pub fn band_color(band: Band) -> Rgba {
    match band {
        Band::Danger => color::DANGER(),
        Band::Warning => color::WARNING(),
        Band::Good => color::SUCCESS(),
    }
}

fn sample_color(pct: f32) -> Rgba {
    band_color(band_for_pct(pct))
}

fn with_alpha(mut c: Rgba, factor: f32) -> Rgba {
    c.a = (c.a * factor).clamp(0.0, 1.0);
    c
}

/// Icon tint: charging/full is success; absent/unknown is muted; discharging
/// uses the current percent band.
fn device_tint(d: &DeviceBattery) -> Rgba {
    match d.status {
        ChargeStatus::Charging | ChargeStatus::Full => color::SUCCESS(),
        ChargeStatus::Discharging => d
            .percent
            .map(|p| sample_color(p as f32))
            .unwrap_or(color::TEXT_MUTED()),
        ChargeStatus::Sleeping
        | ChargeStatus::Disconnected
        | ChargeStatus::Paused
        | ChargeStatus::Unknown => color::TEXT_MUTED(),
    }
}

// ---------------------------------------------------------------------------
// Plugin state
// ---------------------------------------------------------------------------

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
        let state = Arc::new(std::sync::Mutex::new(BatteryState { snapshot: None }));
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
                        let status = match band_for_pct(pct as f32) {
                            Band::Danger => Status::Danger,
                            Band::Warning => Status::Warning,
                            Band::Good => Status::Success,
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
                            .child(icon_box(d.kind.icon(), device_tint(&d)))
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

// ---------------------------------------------------------------------------
// Sampling
// ---------------------------------------------------------------------------

fn record_samples(history: &mut BatteryHistory, devices: &[DeviceBattery], now: Instant) {
    let stale_before = now.checked_sub(STALE_AFTER);
    for dev in devices {
        if matches!(dev.status, ChargeStatus::Disconnected | ChargeStatus::Sleeping) {
            continue;
        }
        let Some(pct) = dev.percent else { continue };
        if let Some(before) = stale_before {
            if dev.last_seen < before {
                continue;
            }
        }
        history.push_sample(&dev.id, pct);
    }
}

// ---------------------------------------------------------------------------
// Chart algorithm
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum GapKind {
    Solid,
    Dashed,
    Hard,
}

fn classify_gap(gap: Duration) -> GapKind {
    if gap <= SOLID_GAP {
        GapKind::Solid
    } else if gap <= BRIDGE_GAP {
        GapKind::Dashed
    } else {
        GapKind::Hard
    }
}

/// Sanitize a single gap-contiguous run of samples.
/// Drops:
/// - momentary needle spikes (`<60s`, `>25%` jump, next sample agrees with prev)
/// - stale wake-up readings (`<600s`, downward drop `>15%`, next sample agrees with new level)
/// Upward fast-charging ramps are preserved.
fn sanitize_piece(samples: &[(SystemTime, f32)]) -> Vec<(SystemTime, f32)> {
    if samples.len() < 2 {
        return samples.to_vec();
    }
    let mut out: Vec<(SystemTime, f32)> = Vec::with_capacity(samples.len());
    out.push(samples[0]);

    for i in 1..samples.len() {
        let (prev_t, prev_p) = *out.last().unwrap();
        let (cur_t, cur_p) = samples[i];
        let dt = dur_since(cur_t, prev_t).as_secs_f32();
        let dp = (cur_p - prev_p).abs();
        let has_next = i + 1 < samples.len();

        if has_next {
            let next_p = samples[i + 1].1;

            // Case A: brief transient needle (either direction) in under a minute.
            if dt < 60.0 && dp > 25.0 {
                let prev_closer = (next_p - prev_p).abs() < (next_p - cur_p).abs();
                if prev_closer {
                    continue; // drop current spike
                }
                if (next_p - cur_p).abs() <= 8.0 {
                    out.pop(); // drop previous outlier (even if out.len() > 1)
                    out.push((cur_t, cur_p));
                    continue;
                }
            }

            // Case B: downward cliff / stale wake-up read over several minutes.
            // e.g. 99% -> 77% in 149s, next 75%: drop the stale 99%.
            if dt < 600.0 && (prev_p - cur_p) > 15.0 {
                if (next_p - cur_p).abs() <= 8.0 {
                    out.pop(); // remove stale previous point
                    out.push((cur_t, cur_p));
                    continue;
                }
            }
        }
        out.push((cur_t, cur_p));
    }
    out
}

/// Choose a time window that fits the actual data span instead of always 24h.
fn choose_chart_span(samples: &[(SystemTime, f32)], now: SystemTime) -> Duration {
    let Some((first, _)) = samples.first() else {
        return Duration::from_secs(24 * 3600);
    };
    let total = dur_since(now, *first);
    if total.is_zero() {
        return MIN_CHART_SPAN;
    }
    let padded = total + total / 20;
    padded.clamp(MIN_CHART_SPAN, MAX_CHART_SPAN)
}

/// Linear interpolation of segment value at `t` (segment must be sorted).
fn interp_at(seg: &[(SystemTime, f32)], t: SystemTime) -> Option<f32> {
    for w in seg.windows(2) {
        let (t0, p0) = w[0];
        let (t1, p1) = w[1];
        if t >= t0 && t <= t1 {
            let span = dur_since(t1, t0).as_secs_f32();
            if span <= 0.0 {
                return Some(p1);
            }
            let frac = (dur_since(t, t0).as_secs_f32() / span).clamp(0.0, 1.0);
            return Some(p0 + (p1 - p0) * frac);
        }
    }
    None
}

/// Clip a continuous segment to `[start, end]`, linearly interpolating edge values.
fn clip_to_window(
    seg: &[(SystemTime, f32)],
    start: SystemTime,
    end: SystemTime,
) -> Vec<(SystemTime, f32)> {
    if seg.is_empty() {
        return Vec::new();
    }
    let first = seg.first().unwrap().0;
    let last = seg.last().unwrap().0;
    if last < start || first > end {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(seg.len() + 2);
    if first < start {
        if let Some(v) = interp_at(seg, start) {
            out.push((start, v));
        }
    }
    for &(t, p) in seg {
        if t >= start && t <= end {
            out.push((t, p));
        }
    }
    if last > end {
        if let Some(v) = interp_at(seg, end) {
            out.push((end, v));
        }
    }
    out.dedup_by_key(|(t, _)| *t);
    out
}

/// Split a polyline at band boundaries (40%, 20%) so each run gets its own color.
fn band_runs(pts: &[(f32, f32, f32)]) -> Vec<(Vec<(f32, f32)>, Rgba)> {
    // pts: (x, y, pct)
    if pts.is_empty() {
        return Vec::new();
    }
    if pts.len() == 1 {
        return vec![(vec![(pts[0].0, pts[0].1)], sample_color(pts[0].2))];
    }

    let mut runs: Vec<(Vec<(f32, f32)>, Rgba)> = Vec::new();
    let mut cur_coords: Vec<(f32, f32)> = vec![(pts[0].0, pts[0].1)];
    let mut cur_band = band_for_pct(pts[0].2);

    for w in pts.windows(2) {
        let (x0, y0, p0) = w[0];
        let (x1, y1, p1) = w[1];
        let next_band = band_for_pct(p1);

        if next_band == cur_band {
            cur_coords.push((x1, y1));
        } else {
            // Insert exact boundary crossing(s) between p0 and p1.
            let mut boundaries: Vec<(f32, Band)> = Vec::new();
            for thresh in [PCT_WARNING_MAX as f32, PCT_DANGER_MAX as f32] {
                let b = band_for_pct(thresh);
                if (p0 > thresh && p1 <= thresh) || (p0 <= thresh && p1 > thresh) {
                    boundaries.push((thresh, b));
                }
            }
            if p0 > p1 {
                // descending: WARNING threshold before DANGER
                boundaries.sort_by(|a, b| b.0.total_cmp(&a.0));
            } else {
                boundaries.sort_by(|a, b| a.0.total_cmp(&b.0));
            }

            for (thresh, _) in boundaries {
                let t = ((p0 - thresh) / (p0 - p1)).clamp(0.0, 1.0);
                let xb = x0 + (x1 - x0) * t;
                let yb = y0 + (y1 - y0) * t;
                cur_coords.push((xb, yb));
                runs.push((std::mem::take(&mut cur_coords), band_color(cur_band)));
                cur_band = band_for_pct(thresh + if p0 > p1 { -0.01 } else { 0.01 });
                cur_coords.push((xb, yb));
            }
            cur_coords.push((x1, y1));
            cur_band = next_band;
        }
    }
    if !cur_coords.is_empty() {
        runs.push((cur_coords, band_color(cur_band)));
    }
    runs
}

/// Paint a polyline with straight linear segments (battery percent is
/// step-quantized; PCHIP would invent fake bumps between plateaus).
fn paint_polyline(window: &mut Window, pts: &[(f32, f32)], color: Rgba) {
    if pts.is_empty() {
        return;
    }
    if pts.len() == 1 {
        let (x, y) = pts[0];
        window.paint_quad(quad(
            Bounds::new(point(px(x - 2.5), px(y - 2.5)), size(px(5.), px(5.))),
            px(2.5),
            color,
            px(0.),
            transparent_black(),
            Default::default(),
        ));
        return;
    }

    let mut builder = PathBuilder::stroke(px(2.0));
    builder.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in pts.iter().skip(1) {
        builder.line_to(point(px(x), px(y)));
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn paint_dashed_line(
    window: &mut Window,
    from: (f32, f32),
    to: (f32, f32),
    color: Rgba,
    dash: f32,
    gap: f32,
) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let mut d = 0.0;
    while d < len {
        let d2 = (d + dash).min(len);
        let a = (from.0 + ux * d, from.1 + uy * d);
        let b = (from.0 + ux * d2, from.1 + uy * d2);
        let mut builder = PathBuilder::stroke(px(1.5));
        builder.move_to(point(px(a.0), px(a.1)));
        builder.line_to(point(px(b.0), px(b.1)));
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
        d += dash + gap;
    }
}

// ---------------------------------------------------------------------------
// Chart rendering
// ---------------------------------------------------------------------------

/// Gap-compressed time axis: active time maps linearly; each hard outage
/// (> BRIDGE_GAP) gets a fixed `HARD_GAP_PX` band regardless of real duration.
#[allow(dead_code)]
struct TimeAxis {
    gap_bands: Vec<(SystemTime, SystemTime, f32, f32)>,
    active_bands: Vec<(SystemTime, SystemTime, f32, f32)>,
    start: SystemTime,
    end: SystemTime,
    left: f32,
    width: f32,
}

impl TimeAxis {
    fn build(
    start: SystemTime,
    #[allow(dead_code)]
    end: SystemTime,
        hard_gaps: &[(SystemTime, SystemTime)],
        left: f32,
        width: f32,
    ) -> Self {
        let mut gaps: Vec<(SystemTime, SystemTime)> = hard_gaps
            .iter()
            .copied()
            .filter(|(a, b)| *b > start && *a < end)
            .map(|(a, b)| (a.max(start), b.min(end)))
            .collect();
        gaps.sort_by_key(|(a, _)| *a);

        let total_secs = dur_since(end, start).as_secs_f32().max(1.0);
        let gap_secs: f32 = gaps
            .iter()
            .map(|(a, b)| dur_since(*b, *a).as_secs_f32())
            .sum();
        let active_secs = (total_secs - gap_secs).max(1.0);

        let gap_px_total = (gaps.len() as f32 * HARD_GAP_PX).min(width * 0.6);
        let per_gap_px = if gaps.is_empty() {
            0.0
        } else {
            gap_px_total / gaps.len() as f32
        };
        let active_px_total = (width - gap_px_total).max(1.0);
        let px_per_active_sec = active_px_total / active_secs;

        let mut gap_bands = Vec::new();
        let mut active_bands = Vec::new();
        let mut cursor_t = start;
        let mut cursor_x = left;

        for (g0, g1) in gaps {
            if g0 > cursor_t {
                let secs = dur_since(g0, cursor_t).as_secs_f32();
                let w = secs * px_per_active_sec;
                active_bands.push((cursor_t, g0, cursor_x, cursor_x + w));
                cursor_x += w;
            }
            let gw = per_gap_px;
            gap_bands.push((g0, g1, cursor_x, cursor_x + gw));
            cursor_x += gw;
            cursor_t = g1;
        }
        if cursor_t < end {
            let secs = dur_since(end, cursor_t).as_secs_f32();
            let w = secs * px_per_active_sec;
            active_bands.push((cursor_t, end, cursor_x, cursor_x + w));
        }

        Self {
            gap_bands,
            active_bands,
            start,
            end,
            left,
            width,
        }
    }

    fn x_at(&self, t: SystemTime) -> f32 {
        for &(g0, g1, x0, x1) in &self.gap_bands {
            if t >= g0 && t <= g1 {
                let span = dur_since(g1, g0).as_secs_f32().max(1.0);
                let frac = dur_since(t, g0).as_secs_f32() / span;
                return x0 + (x1 - x0) * frac.clamp(0.0, 1.0);
            }
        }
        for &(a0, a1, x0, x1) in &self.active_bands {
            if t >= a0 && t <= a1 {
                let span = dur_since(a1, a0).as_secs_f32().max(1.0);
                let frac = dur_since(t, a0).as_secs_f32() / span;
                return x0 + (x1 - x0) * frac.clamp(0.0, 1.0);
            }
        }
        if t < self.start {
            self.left
        } else {
            self.left + self.width
        }
    }
}

fn draw_battery_chart(
    raw_samples: &[(SystemTime, f32)],
    bounds: Bounds<Pixels>,
    window: &mut Window,
    app: &mut App,
    hover: Option<(f32, f32)>,
) {
    let pad = px(2.);
    let left_pad = px(24.);
    let bottom_pad = px(13.);

    let left = bounds.origin.x + left_pad;
    let right = bounds.origin.x + bounds.size.width - pad;
    let top = bounds.origin.y + pad;
    let bottom = bounds.origin.y + bounds.size.height - bottom_pad;
    let width = f32::from(right - left).max(1.0);
    let height = f32::from(bottom - top).max(1.0);

    let now = SystemTime::now();
    let span = choose_chart_span(raw_samples, now);
    let start = sat_sub_sys(now, span);

    let to_y = |pct: f32| bottom - px(height * (pct.clamp(0.0, 100.0) / 100.0));

    // ---- Split raw samples by gap, sanitize each contiguous run ----
    struct Piece {
        pts: Vec<(SystemTime, f32)>,
        incoming: Option<GapKind>,
    }
    let mut hard_gaps: Vec<(SystemTime, SystemTime)> = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();

    let mut run_start = 0;
    for i in 1..=raw_samples.len() {
        let should_break = i == raw_samples.len() || {
            let gap = dur_since(raw_samples[i].0, raw_samples[i - 1].0);
            !matches!(classify_gap(gap), GapKind::Solid)
        };
        if !should_break {
            continue;
        }
        let run = sanitize_piece(&raw_samples[run_start..i]);
        if !run.is_empty() {
            let incoming = if run_start == 0 {
                None
            } else {
                let gap = dur_since(
                    raw_samples[run_start].0,
                    raw_samples[run_start - 1].0,
                );
                let kind = classify_gap(gap);
                if matches!(kind, GapKind::Hard) {
                    hard_gaps.push((
                        raw_samples[run_start - 1].0,
                        raw_samples[run_start].0,
                    ));
                }
                Some(kind)
            };
            pieces.push(Piece { pts: run, incoming });
        }
        run_start = i;
    }

    // ---- Build TimeAxis once (gap-compressed) ----
    let axis = TimeAxis::build(start, now, &hard_gaps, f32::from(left), width);

    // ---- Build draw pieces once (no decimation) ----
    struct DrawPiece {
        coords: Vec<(f32, f32, f32)>, // (x, y, pct)
        incoming: Option<GapKind>,
    }
    let mut draw_pieces: Vec<DrawPiece> = Vec::new();
    let mut visible_pts: Vec<(SystemTime, f32, f32, f32)> = Vec::new();

    for (i, piece) in pieces.iter().enumerate() {
        let is_last = i == pieces.len() - 1;
        let mut seg = clip_to_window(&piece.pts, start, now);
        if seg.is_empty() {
            continue;
        }
        if is_last {
            let last_t = seg.last().unwrap().0;
            if dur_since(now, last_t) <= SOLID_GAP {
                let last_p = seg.last().unwrap().1;
                seg.push((now, last_p));
            }
        }
        let mut coords: Vec<(f32, f32, f32)> = Vec::new();
        for (t, p) in seg {
            let x = axis.x_at(t);
            let y = f32::from(to_y(p));
            if let Some(last) = coords.last() {
                if (x - last.0).abs() < 0.5 && (p - last.2).abs() < 0.5 {
                    continue;
                }
            }
            coords.push((x, y, p));
            visible_pts.push((t, p, x, y));
        }
        if !coords.is_empty() {
            draw_pieces.push(DrawPiece {
                coords,
                incoming: piece.incoming,
            });
        }
    }

    // ---- Background: hard-outage shading (> BRIDGE_GAP) ----
    for &(g0, g1, x0, x1) in &axis.gap_bands {
        let w = (x1 - x0).max(0.0);
        if w > 1.0 {
            window.paint_quad(fill(
                Bounds::new(point(px(x0), top), size(px(w), px(height))),
                rgba(0xffffff06),
            ));
            if w > 36.0 {
                let secs = dur_since(g1, g0).as_secs();
                let label = if secs >= 3600 {
                    format!("offline {}h", secs / 3600)
                } else {
                    format!("offline {}m", (secs / 60).max(1))
                };
                draw_text(
                    window,
                    app,
                    &label,
                    point(px((x0 + x1) / 2.0), top + px(3.)),
                    px(7.5),
                    with_alpha(color::TEXT_MUTED(), 0.85),
                    gpui::TextAlign::Center,
                );
            }
        }
    }

    // ---- Grid + labels ----
    for pct in [0.0_f32, 50.0, 100.0] {
        let y = to_y(pct);
        window.paint_quad(fill(
            Bounds::new(point(left, y), size(px(width), px(1.))),
            color::GRID_LINE(),
        ));
        draw_text(
            window,
            app,
            &format!("{}", pct as i32),
            point(left - px(4.), y - px(5.)),
            px(8.),
            color::TEXT_MUTED(),
            gpui::TextAlign::Right,
        );
    }

    // X-axis labels.
    let left_label = format_axis_time(start, now);
    let mid_time = start + span / 2;
    let mid_label = format_axis_time(mid_time, now);
    let right_label = "now".to_string();

    draw_text(window, app, &left_label, point(left, bottom + px(1.)), px(8.), color::TEXT_MUTED(), gpui::TextAlign::Left);
    draw_text(window, app, &mid_label, point(px((f32::from(left) + f32::from(right)) / 2.0), bottom + px(1.)), px(8.), color::TEXT_MUTED(), gpui::TextAlign::Center);
    draw_text(window, app, &right_label, point(right, bottom + px(1.)), px(8.), color::TEXT_MUTED(), gpui::TextAlign::Right);

    if visible_pts.is_empty() {
        let plot = Bounds::new(point(left, top), size(px(width), px(height)));
        let msg = if raw_samples.is_empty() {
            "No battery data"
        } else {
            "No data in this window"
        };
        draw_centered_text(window, app, msg, plot, color::TEXT_MUTED());
        return;
    }

    // ---- Draw segments, band-colored runs, dashed bridges ----
    let mut prev_end: Option<(f32, f32, Rgba)> = None;
    for dp in &draw_pieces {
        // Draw dashed bridge using piece's first visible coord directly:
        if matches!(dp.incoming, Some(GapKind::Dashed)) {
            if let Some((px0, py0, _)) = prev_end {
                if let Some(&(x1, y1, p1)) = dp.coords.first() {
                    paint_dashed_line(
                        window,
                        (px0, py0),
                        (x1, y1),
                        sample_color(p1),
                        4.0,
                        3.0,
                    );
                }
            }
        }

        if dp.coords.len() == 1 {
            let (x, y, p) = dp.coords[0];
            window.paint_quad(quad(
                Bounds::new(point(px(x - 2.5), px(y - 2.5)), size(px(5.), px(5.))),
                px(2.5),
                sample_color(p),
                px(0.),
                transparent_black(),
                Default::default(),
            ));
            prev_end = Some((x, y, sample_color(p)));
            continue;
        }

        for (run, col) in band_runs(&dp.coords) {
            if run.len() == 1 {
                let (x, y) = run[0];
                window.paint_quad(quad(
                    Bounds::new(point(px(x - 2.5), px(y - 2.5)), size(px(5.), px(5.))),
                    px(2.5),
                    col,
                    px(0.),
                    transparent_black(),
                    Default::default(),
                ));
            } else {
                paint_polyline(window, &run, col);
            }
        }
        if let Some(&(x, y, p)) = dp.coords.last() {
            prev_end = Some((x, y, sample_color(p)));
        }
    }

    // ---- Hover ----
    let Some((mx, my)) = hover else { return };
    let left_local = f32::from(left_pad);
    let right_local = f32::from(bounds.size.width - pad);
    let top_local = f32::from(pad);
    let bottom_local = f32::from(bounds.size.height - bottom_pad);
    if mx < left_local || mx > right_local || my < top_local || my > bottom_local {
        return;
    }
    let abs_mx = f32::from(bounds.origin.x) + mx;
    let nearest = visible_pts.iter().min_by(|a, b| {
        (a.2 - abs_mx).abs().total_cmp(&(b.2 - abs_mx).abs())
    });
    let Some(&(at, pct, px_x, px_y)) = nearest else { return };

    if (px_x - abs_mx).abs() > HOVER_SNAP_PX {
        return;
    }

    window.paint_quad(fill(
        Bounds::new(point(px(px_x), top), size(px(1.), px(height))),
        rgba(0xffffff30),
    ));
    window.paint_quad(quad(
        Bounds::new(point(px(px_x - 3.), px(px_y - 3.)), size(px(6.), px(6.))),
        px(3.),
        sample_color(pct),
        px(0.),
        transparent_black(),
        Default::default(),
    ));

    let tip = format!(
        "{} · {}% · {}",
        format_hhmm(at),
        pct.round() as i32,
        format_age(at)
    );
    let abs_cursor = (
        f32::from(bounds.origin.x) + mx,
        f32::from(bounds.origin.y) + my,
    );
    draw_chart_tooltip(window, app, &tip, abs_cursor, bounds);
}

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
            let Some(geom) = geom else { return };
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

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

fn format_hhmm(st: SystemTime) -> String {
    let secs = st.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let sod = secs % 86400;
    format!("{:02}:{:02}", sod / 3600, (sod % 3600) / 60)
}

fn format_axis_time(t: SystemTime, now: SystemTime) -> String {
    let age = dur_since(now, t).as_secs();
    if age >= 24 * 3600 {
        let days = age / 86400;
        format!("-{}d {}", days, format_hhmm(t))
    } else if age >= 3600 {
        let hours = age / 3600;
        let mins = (age % 3600) / 60;
        if mins == 0 {
            format!("-{hours}h")
        } else {
            format!("-{hours}h{mins:02}")
        }
    } else {
        format!("-{}m", (age / 60).max(1))
    }
}

fn format_age(st: SystemTime) -> String {
    let age = SystemTime::now().duration_since(st).unwrap_or_default().as_secs();
    if age < 60 {
        "now".into()
    } else if age < 3600 {
        format!("{}m ago", age / 60)
    } else if age < 86400 {
        format!("{}h ago", age / 3600)
    } else {
        format!("{}d ago", age / 86400)
    }
}

fn draw_text(
    window: &mut Window,
    app: &mut App,
    text: &str,
    origin: gpui::Point<Pixels>,
    size_px: Pixels,
    color: Rgba,
    align: gpui::TextAlign,
) {
    if text.is_empty() {
        return;
    }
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
    let line = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        size_px,
        &[run],
        None,
    );
    let width = line.width();
    let x = match align {
        gpui::TextAlign::Right => origin.x - width,
        gpui::TextAlign::Center => origin.x - width / 2.0,
        gpui::TextAlign::Left => origin.x,
    };
    let _ = line.paint(point(x, origin.y), size_px, gpui::TextAlign::Left, None, window, app);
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
    let line = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        font::SUBTITLE_SIZE(),
        &[run],
        None,
    );
    let width = f32::from(line.width());
    let height = f32::from(font::SUBTITLE_SIZE());
    let x = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - width) / 2.0;
    let y = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - height) / 2.0;
    let _ = line.paint(point(px(x), px(y)), font::SUBTITLE_SIZE(), gpui::TextAlign::Left, None, window, app);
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
    let line = window.text_system().shape_line(
        SharedString::from(text.to_string()),
        font::TITLE_SIZE(),
        &[run],
        None,
    );
    let text_w = f32::from(line.width());
    let text_h = f32::from(font::TITLE_SIZE());
    let pad = f32::from(px(6.));
    let box_w = text_w + pad * 2.0;
    let box_h = text_h + f32::from(px(4.));
    let min_x = f32::from(bounds.origin.x) + f32::from(px(4.));
    let max_x = (f32::from(bounds.origin.x + bounds.size.width) - box_w - f32::from(px(4.))).max(min_x);
    let min_y = f32::from(bounds.origin.y) + f32::from(px(4.));
    let max_y = (f32::from(bounds.origin.y + bounds.size.height) - box_h - f32::from(px(4.))).max(min_y);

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

fn epoch_to_system(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64)
}

fn dur_since(a: SystemTime, b: SystemTime) -> Duration {
    a.duration_since(b).unwrap_or_default()
}

fn sat_sub_sys(a: SystemTime, d: Duration) -> SystemTime {
    a.checked_sub(d).unwrap_or(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_drops_needle_spike_and_wake_cliff() {
        let t = SystemTime::now();
        let needle = vec![
            (t - Duration::from_secs(60), 87.0),
            (t - Duration::from_secs(29), 21.0),
            (t, 24.0),
        ];
        let out = sanitize_piece(&needle);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].1, 21.0);

        let cliff = vec![
            (t - Duration::from_secs(149), 99.0),
            (t, 77.0),
            (t + Duration::from_secs(466), 75.0),
        ];
        let out = sanitize_piece(&cliff);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].1, 77.0);
    }

    #[test]
    fn sanitize_keeps_fast_charge_ramp() {
        let t = SystemTime::now();
        let ramp = vec![
            (t, 21.0),
            (t + Duration::from_secs(45), 24.0),
            (t + Duration::from_secs(390), 50.0),
            (t + Duration::from_secs(600), 65.0),
        ];
        let out = sanitize_piece(&ramp);
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn adaptive_span_fits_16h_data() {
        let now = SystemTime::now();
        let first = now - Duration::from_secs(16 * 3600);
        let samples = vec![(first, 50.0), (now, 68.0)];
        let span = choose_chart_span(&samples, now);
        assert!(span >= Duration::from_secs(16 * 3600));
        assert!(span < Duration::from_secs(18 * 3600));
    }

    #[test]
    fn gap_classification() {
        assert!(matches!(classify_gap(Duration::from_secs(28 * 60)), GapKind::Solid));
        assert!(matches!(classify_gap(Duration::from_secs(90 * 60)), GapKind::Dashed));
        assert!(matches!(classify_gap(Duration::from_secs(3 * 3600)), GapKind::Hard));
        assert!(matches!(classify_gap(Duration::from_secs(8 * 3600)), GapKind::Hard));
    }
}
