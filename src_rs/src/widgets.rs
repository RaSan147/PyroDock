use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, Div, Rgba, SharedString, div, px, svg};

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
