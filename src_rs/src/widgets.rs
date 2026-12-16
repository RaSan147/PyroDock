use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Rgba, SharedString, div, point, px, quad, size, svg, transparent_black,
};

use crate::icons::icon_path;
use crate::theme::{color, font, radius};
use crate::window::DockView;

pub fn icon_box(icon: &str, tint: Rgba) -> Div {
    div()
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::ICONBOX)
        .bg(color::ICON_BOX_BG)
        .border_1()
        .border_color(color::ICON_BOX_BORDER)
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
        .bg(color::TILE_BG)
        .border_1()
        .border_color(color::TILE_BORDER)
}

pub fn action_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    action: &'static str,
    icon: &'static str,
    enabled: bool,
) -> AnyElement {
    let element_id = SharedString::from(format!("action-{plugin_id}-{action}"));
    let mut button = div()
        .id(element_id)
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG)
        .border_1()
        .border_color(color::ACTION_BORDER)
        .cursor_pointer()
        .child(
            svg()
                .path(icon_path(icon))
                .size(px(14.))
                .text_color(if enabled {
                    color::TEXT_SECONDARY
                } else {
                    color::TEXT_MUTED
                }),
        );
    if enabled {
        button = button
            .hover(|style| style.bg(color::BTN_BG_HOVER).border_color(color::BTN_BORDER_HOVER))
            .active(|style| style.bg(color::BTN_BG_PRESS))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                this.plugin_action(plugin_id, action, cx);
            }));
    } else {
        button = button.opacity(0.45);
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
        .bg(color::BTN_BG)
        .border_1()
        .border_color(color::ACTION_BORDER)
        .text_size(px(11.))
        .text_color(color::TEXT_PRIMARY)
        .cursor_pointer()
        .child(label);
    if enabled {
        button = button
            .hover(|style| style.bg(color::BTN_BG_HOVER).border_color(color::BTN_BORDER_HOVER))
            .active(|style| style.bg(color::BTN_BG_PRESS))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                cx.stop_propagation();
                this.plugin_action(plugin_id, action, cx);
            }));
    } else {
        button = button.opacity(0.45);
    }
    button.into_any_element()
}

pub fn menu_button(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    key: &'static str,
    label: impl Into<SharedString>,
) -> AnyElement {
    let label = label.into();
    let element_id = SharedString::from(format!(
        "menu-button-{plugin_id}-{key}-{}",
        label.as_ref()
    ));
    div()
        .id(element_id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BTN)
        .bg(color::BTN_BG)
        .border_1()
        .border_color(color::ACTION_BORDER)
        .text_size(px(11.))
        .text_color(color::TEXT_PRIMARY)
        .cursor_pointer()
        .hover(|style| style.bg(color::BTN_BG_HOVER).border_color(color::BTN_BORDER_HOVER))
        .active(|style| style.bg(color::BTN_BG_PRESS))
        .child(label)
        .on_click(cx.listener(
            move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_plugin_dropdown(plugin_id, key, event.position(), window, cx);
            },
        ))
        .into_any_element()
}

pub fn detail_text(text: impl Into<SharedString>, color: Rgba) -> AnyElement {
    div()
        .text_size(px(10.))
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

pub fn chart(series: Vec<(Vec<f32>, Rgba)>, height: f32) -> AnyElement {
    let series = std::sync::Arc::new(series);
    div()
        .h(px(height))
        .w_full()
        .child(gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                use gpui::{PathBuilder, point};
                let left = bounds.origin.x + px(2.);
                let right = bounds.origin.x + bounds.size.width - px(3.);
                let top = bounds.origin.y + px(14.);
                let bottom = bounds.origin.y + bounds.size.height - px(3.);
                let width = f32::from(right - left);
                let height = f32::from(bottom - top);
                for (values, tint) in series.iter() {
                    if values.is_empty() {
                        continue;
                    }
                    let n = values.len();
                    let start = 60usize.saturating_sub(n);
                    let mut builder = PathBuilder::stroke(px(1.5));
                    for (index, value) in values.iter().enumerate() {
                        let ratio = (start + index) as f32 / 59.0_f32.max(1.0);
                        let x = left + px(width * ratio);
                        let y = bottom - px(height * (value.clamp(0.0, 100.0) / 100.0));
                        if index == 0 {
                            builder.move_to(point(x, y));
                        } else {
                            builder.line_to(point(x, y));
                        }
                    }
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, *tint);
                    }
                }
            },
        ))
        .into_any_element()
}

pub fn small_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(font::SUBTITLE_SIZE)
        .text_color(color::TEXT_SECONDARY)
        .child(text.into())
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
                    color::BTN_BG_HOVER,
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
                        color::ACCENT,
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                }
                if enabled {
                    let handle_x = bounds.origin.x
                        + px(f32::from(bounds.size.width) * fraction);
                    let handle_top = bounds.origin.y
                        + px((f32::from(bounds.size.height) - 10.0) / 2.0);
                    window.paint_quad(quad(
                        Bounds::new(
                            point(handle_x - px(5.), handle_top),
                            size(px(10.), px(10.)),
                        ),
                        px(5.),
                        color::TEXT_PRIMARY,
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                    let bounds_copy = bounds;
                    let weak_down = weak.clone();
                    window.on_mouse_event(
                        move |event: &MouseDownEvent, _phase, _window, cx| {
                            if event.button != MouseButton::Left
                                || !bounds_copy.contains(&event.position)
                            {
                                return;
                            }
                            let width = f32::from(bounds_copy.size.width);
                            if width <= 0.0 {
                                return;
                            }
                            let fraction = (f32::from(
                                event.position.x - bounds_copy.origin.x,
                            ) / width)
                                .clamp(0.0, 1.0);
                            let value = (fraction * 100.0).round() as i32;
                            weak_down
                                .update(cx, |this, cx| {
                                    this.begin_slider_drag(
                                        plugin_id,
                                        control,
                                        bounds_copy,
                                        value,
                                        cx,
                                    );
                                })
                                .ok();
                        },
                    );
                }
                let weak_move = weak.clone();
                window.on_mouse_event(
                    move |event: &MouseMoveEvent, _phase, _window, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            weak_move
                                .update(cx, |this, cx| {
                                    this.update_slider_drag(event.position, cx);
                                })
                                .ok();
                        }
                    },
                );
                let weak_up = weak.clone();
                window.on_mouse_event(
                    move |_event: &MouseUpEvent, _phase, _window, cx| {
                        weak_up
                            .update(cx, |this, cx| this.end_slider_drag(cx))
                            .ok();
                    },
                );
            },
        )
        .size_full(),
    );
    slider.into_any_element()
}
