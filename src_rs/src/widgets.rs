use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, Entity, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Rgba, SharedString, Window, div, fill, point, px, quad, size,
    svg, transparent_black,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputState};
use gpui_component::theme::{Theme, ThemeMode};

use crate::icons::icon_path;
use crate::theme::{color, font, radius};
use crate::window::DockView;

/// Monitors push one sample per second and the chart keeps a one-minute window.
pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
pub const HISTORY_LEN: usize = 60;

pub struct ChartSeries {
    pub samples: Vec<(Instant, f32)>,
    pub color: Rgba,
}

impl ChartSeries {
    pub fn new(samples: Vec<(Instant, f32)>, color: Rgba) -> Self {
        Self { samples, color }
    }
}

/// The one text field used everywhere. Editing, selection, clipboard, undo and IME
/// come from `gpui-component`; this only keeps clicks from reaching the dock.
pub fn text_field(input: &Entity<InputState>) -> Div {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(Input::new(input).small())
}

pub fn new_input(
    placeholder: impl Into<SharedString>,
    value: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let (placeholder, value) = (placeholder.into(), value.into());
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder)
            .default_value(value)
    })
}

/// Keep the component library's palette in step with the dock theme.
pub fn sync_input_theme(light: bool, cx: &mut App) {
    let mode = if light { ThemeMode::Light } else { ThemeMode::Dark };
    Theme::change(mode, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = color::BTN_BG().into();
    theme.foreground = color::TEXT_PRIMARY().into();
    theme.muted_foreground = color::TEXT_MUTED().into();
    theme.input = color::ACTION_BORDER().into();
    theme.ring = color::ACCENT().into();
    theme.caret = color::ACCENT().into();
    theme.font_family = font::FAMILY().into();
    theme.font_size = px(12.);
    Theme::sync_base(cx);
}

pub fn icon_box(icon: &str, tint: Rgba) -> Div {
    div()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::ICONBOX)
        .bg(color::ICON_BOX_BG())
        .border_1()
        .border_color(color::ICON_BOX_BORDER())
        .child(svg().path(icon_path(icon)).size(px(15.)).text_color(tint))
}

pub fn tile_card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(8.))
        .py(px(5.))
        .rounded(radius::TILE)
        .bg(color::TILE_BG())
        .border_1()
        .border_color(color::TILE_BORDER())
}

pub struct TextTooltip(pub SharedString);

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut gpui::Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(radius::MENUITEM)
            .bg(color::MENU_BG())
            .border_1()
            .border_color(color::MENU_BORDER())
            .font_family(font::FAMILY())
            .text_size(font::MENU_SIZE())
            .text_color(color::TEXT_PRIMARY())
            .child(self.0.clone())
    }
}

pub fn action_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    action: &'static str,
    icon: &'static str,
    tooltip: impl Into<SharedString>,
    enabled: bool,
) -> AnyElement {
    let element_id = SharedString::from(format!("action-{plugin_id}-{action}"));
    let tooltip = tooltip.into();
    let mut button = div()
        .id(element_id)
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG())
        .border_1()
        .border_color(color::ACTION_BORDER())
        .cursor_pointer()
        .child(
            svg()
                .path(icon_path(icon))
                .size(px(14.))
                .text_color(if enabled {
                    color::TEXT_SECONDARY()
                } else {
                    color::TEXT_MUTED()
                }),
        );
    if enabled {
        button = button
            .hover(|style| {
                style
                    .bg(color::BTN_BG_HOVER())
                    .border_color(color::BTN_BORDER_HOVER())
            })
            .active(|style| style.bg(color::BTN_BG_PRESS()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                this.plugin_action(plugin_id, action, cx);
            }));
    } else {
        button = button.opacity(0.45);
    }
    if !tooltip.is_empty() {
        button = button.tooltip(move |_window, cx| cx.new(|_| TextTooltip(tooltip.clone())).into());
    }
    button.into_any_element()
}

pub fn text_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    action: &'static str,
    label: impl Into<SharedString>,
    enabled: bool,
) -> AnyElement {
    let label = label.into();
    let element_id = SharedString::from(format!(
        "text-action-{plugin_id}-{action}-{}",
        label.as_ref()
    ));
    let mut button = div()
        .id(element_id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG())
        .border_1()
        .border_color(color::ACTION_BORDER())
        .text_size(px(11.))
        .text_color(color::TEXT_PRIMARY())
        .cursor_pointer()
        .child(label);
    if enabled {
        button = button
            .hover(|style| {
                style
                    .bg(color::BTN_BG_HOVER())
                    .border_color(color::BTN_BORDER_HOVER())
            })
            .active(|style| style.bg(color::BTN_BG_PRESS()))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                this.plugin_action(plugin_id, action, cx);
            }));
    } else {
        button = button.opacity(0.45);
    }
    button.into_any_element()
}

pub enum NavigationIcon {
    #[allow(dead_code)]
    Text(&'static str),
    Svg(&'static str),
}

fn navigation_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    action: &'static str,
    icon: NavigationIcon,
) -> AnyElement {
    match icon {
        NavigationIcon::Text(glyph) => text_button(cx, plugin_id, action, glyph, true),
        NavigationIcon::Svg(icon) => action_button(cx, plugin_id, action, icon, "", true),
    }
}

pub fn previous_next_selector(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    previous_action: &'static str,
    next_action: &'static str,
    content: AnyElement,
    previous_icon: NavigationIcon,
    next_icon: NavigationIcon,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(navigation_button(
            cx,
            plugin_id,
            previous_action,
            previous_icon,
        ))
        .child(content)
        .child(navigation_button(cx, plugin_id, next_action, next_icon))
        .into_any_element()
}

pub fn menu_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    key: &'static str,
    label: impl Into<SharedString>,
) -> AnyElement {
    let label = label.into();
    let element_id =
        SharedString::from(format!("menu-button-{plugin_id}-{key}-{}", label.as_ref()));
    div()
        .id(element_id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG())
        .border_1()
        .border_color(color::ACTION_BORDER())
        .text_size(px(11.))
        .text_color(color::TEXT_PRIMARY())
        .cursor_pointer()
        .hover(|style| {
            style
                .bg(color::BTN_BG_HOVER())
                .border_color(color::BTN_BORDER_HOVER())
        })
        .active(|style| style.bg(color::BTN_BG_PRESS()))
        .child(label)
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.open_plugin_dropdown(plugin_id, key, event.position(), window, cx);
        }))
        .into_any_element()
}

pub fn detail_text(text: impl Into<SharedString>, color: Rgba) -> AnyElement {
    div()
        .text_size(px(10.))
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

/// Draw time-positioned sample series.
///
/// The chart displays the sample stream delayed by one sample interval, fades old data
/// at the left horizon, and eases the segment at the right edge.
pub fn chart(series: Vec<ChartSeries>, height: f32) -> AnyElement {
    let series = std::sync::Arc::new(series);
    div()
        .h(px(height))
        .w_full()
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    use gpui::{PathBuilder, point};
                    let left = bounds.origin.x + px(2.);
                    let right = bounds.origin.x + bounds.size.width - px(3.);
                    let top = bounds.origin.y + px(2.);
                    let bottom = bounds.origin.y + bounds.size.height - px(2.);
                    let width = f32::from(right - left);
                    let height = f32::from(bottom - top);
                    let now = Instant::now();
                    let display_time = now.checked_sub(SAMPLE_INTERVAL).unwrap_or(now);
                    let span = (HISTORY_LEN.saturating_sub(1) as f32
                        * SAMPLE_INTERVAL.as_secs_f32())
                    .max(0.001);
                    for fraction in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                        let y = bottom - px(height * fraction);
                        window.paint_quad(fill(
                            Bounds::new(point(left, y), size(px(width.max(1.0)), px(1.))),
                            color::GRID_LINE(),
                        ));
                    }
                    for series in series.iter() {
                        if series.samples.is_empty() {
                            continue;
                        }
                        let mut points = Vec::new();
                        let mut last_visible: Option<(Instant, f32)> = None;
                        for &(at, value) in &series.samples {
                            if at > display_time {
                                break;
                            }
                            let age = display_time.saturating_duration_since(at).as_secs_f32();
                            let ratio = 1.0 - age / span;
                            if ratio < 0.0 {
                                continue;
                            }
                            let x = left + px(width * ratio);
                            let y = bottom - px(height * (value.clamp(0.0, 100.0) / 100.0));
                            points.push((x, y, ratio));
                            last_visible = Some((at, value));
                        }
                        if let Some((prev_at, prev_value)) = last_visible {
                            if let Some(&(next_at, next_value)) =
                                series.samples.iter().find(|(at, _)| *at > display_time)
                            {
                                let dt = next_at
                                    .saturating_duration_since(prev_at)
                                    .as_secs_f32()
                                    .max(0.001);
                                let progress = (display_time
                                    .saturating_duration_since(prev_at)
                                    .as_secs_f32()
                                    / dt)
                                    .clamp(0.0, 1.0);
                                let eased = 1.0 - (1.0 - progress).powi(3);
                                let value = prev_value + (next_value - prev_value) * eased;
                                let y = bottom - px(height * (value.clamp(0.0, 100.0) / 100.0));
                                points.push((right, y, 1.0));
                            } else {
                                // No newer sample yet: hold the latest value to the right edge.
                                let y =
                                    bottom - px(height * (prev_value.clamp(0.0, 100.0) / 100.0));
                                points.push((right, y, 1.0));
                            }
                        } else if let Some(&(_, value)) = series.samples.last() {
                            // Just started sampling: show the first value at the right edge.
                            let y = bottom - px(height * (value.clamp(0.0, 100.0) / 100.0));
                            points.push((right, y, 1.0));
                        }
                        let fade_horizon = 0.12;
                        let fade_end = points
                            .windows(2)
                            .position(|segment| (segment[0].2 + segment[1].2) * 0.5 >= fade_horizon)
                            .unwrap_or(points.len().saturating_sub(1));
                        for segment in points.windows(2).take(fade_end) {
                            let (x1, y1, ratio1) = segment[0];
                            let (x2, y2, ratio2) = segment[1];
                            let fade_progress =
                                (((ratio1 + ratio2) * 0.5) / fade_horizon).clamp(0.0, 1.0);
                            let mut tint = series.color;
                            tint.a *= fade_progress * fade_progress * (3.0 - 2.0 * fade_progress);
                            let mut builder = PathBuilder::stroke(px(1.5));
                            builder.move_to(point(x1, y1));
                            builder.line_to(point(x2, y2));
                            if let Ok(path) = builder.build() {
                                window.paint_path(path, tint);
                            }
                        }
                        if let Some(&(x, y, _)) = points.get(fade_end) {
                            let mut builder = PathBuilder::stroke(px(1.5));
                            builder.move_to(point(x, y));
                            for &(x, y, _) in points.iter().skip(fade_end + 1) {
                                builder.line_to(point(x, y));
                            }
                            if points.len() > fade_end + 1 {
                                if let Ok(path) = builder.build() {
                                    window.paint_path(path, series.color);
                                }
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// A chart with its legend row and a scale hint in the corner. Reused by every
/// plugin that shows a time-series graph.
pub fn chart_panel<const N: usize>(
    legends: [(&'static str, Rgba); N],
    scale_label: impl Into<SharedString>,
    series: Vec<ChartSeries>,
    height: f32,
) -> AnyElement {
    let mut legend_row = div().flex().gap(px(12.));
    for (name, tint) in legends {
        legend_row = legend_row.child(div().text_size(px(9.)).text_color(tint).child(name));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .w_full()
                .justify_between()
                .child(legend_row)
                .child(
                    div()
                        .text_size(px(9.))
                        .text_color(color::TEXT_MUTED())
                        .child(scale_label.into()),
                ),
        )
        .child(chart(series, height))
        .into_any_element()
}

pub fn slider(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    control: &'static str,
    value: Option<i32>,
) -> AnyElement {
    let weak = cx.weak_entity();
    let enabled = value.is_some();
    let initial = value.unwrap_or(0).clamp(0, 100);
    let slider = div().flex_1().min_w(px(0.)).h(px(18.)).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _cx| {
                let track_height = px(4.);
                let track_top = bounds.origin.y
                    + px((f32::from(bounds.size.height) - f32::from(track_height)) / 2.0);
                let track = Bounds::new(
                    point(bounds.origin.x, track_top),
                    size(bounds.size.width, track_height),
                );
                window.paint_quad(quad(
                    track,
                    px(2.),
                    color::BTN_BG_HOVER(),
                    px(0.),
                    transparent_black(),
                    Default::default(),
                ));
                let fraction = if enabled { initial as f32 / 100.0 } else { 0.0 };
                let fill_width = px(f32::from(bounds.size.width) * fraction);
                if f32::from(fill_width) > 0.5 {
                    window.paint_quad(quad(
                        Bounds::new(track.origin, size(fill_width, track_height)),
                        px(2.),
                        color::ACCENT(),
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                }
                if enabled {
                    let handle_x = bounds.origin.x + px(f32::from(bounds.size.width) * fraction);
                    let handle_top =
                        bounds.origin.y + px((f32::from(bounds.size.height) - 10.0) / 2.0);
                    window.paint_quad(quad(
                        Bounds::new(point(handle_x - px(5.), handle_top), size(px(10.), px(10.))),
                        px(5.),
                        color::TEXT_PRIMARY(),
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                    let bounds_copy = bounds;
                    let weak_down = weak.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, _phase, _window, cx| {
                        if event.button != MouseButton::Left
                            || !bounds_copy.contains(&event.position)
                        {
                            return;
                        }
                        let width = f32::from(bounds_copy.size.width);
                        if width <= 0.0 {
                            return;
                        }
                        let fraction = (f32::from(event.position.x - bounds_copy.origin.x) / width)
                            .clamp(0.0, 1.0);
                        let value = (fraction * 100.0).round() as i32;
                        weak_down
                            .update(cx, |this, cx| {
                                this.begin_slider_drag(plugin_id, control, bounds_copy, value, cx);
                            })
                            .ok();
                    });
                }
                let weak_move = weak.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, _phase, _window, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        weak_move
                            .update(cx, |this, cx| {
                                this.update_slider_drag(event.position, cx);
                            })
                            .ok();
                    }
                });
                let weak_up = weak.clone();
                window.on_mouse_event(move |_event: &MouseUpEvent, _phase, _window, cx| {
                    weak_up.update(cx, |this, cx| this.end_slider_drag(cx)).ok();
                });
            },
        )
        .size_full(),
    );
    slider.into_any_element()
}
