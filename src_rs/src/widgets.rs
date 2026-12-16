use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Div, FocusHandle,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Rgba, ShapedLine,
    SharedString, TextAlign, TextRun, div, fill, point, px, quad, rgba, size, svg,
    transparent_black,
};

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    /// Any printable character.
    Text,
    /// Digits and a single decimal point, with at most 12 decimals.
    Decimal,
}

#[derive(Default, Clone, Copy)]
pub struct InputOutcome {
    pub changed: bool,
    pub submitted: bool,
    pub cancelled: bool,
}

struct TextInputState {
    focus: FocusHandle,
    draft: String,
    cursor: usize,
    anchor: usize,
    placeholder: String,
    mode: InputMode,
    last_line: Option<ShapedLine>,
    dragging: bool,
}

impl TextInputState {
    fn selection(&self) -> (usize, usize) {
        if self.anchor <= self.cursor {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
        }
    }

    fn insert_char(&mut self, ch: char) -> bool {
        if !self.allows_char(ch) {
            return false;
        }
        let (start, end) = self.selection();
        let mut buf = [0u8; 4];
        let encoded = ch.encode_utf8(&mut buf);
        self.draft.replace_range(start..end, encoded);
        self.cursor = start + encoded.len();
        self.anchor = self.cursor;
        true
    }

    fn insert_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            changed |= self.insert_char(ch);
        }
        changed
    }

    fn allows_char(&self, ch: char) -> bool {
        match self.mode {
            InputMode::Text => !ch.is_control(),
            InputMode::Decimal => {
                if !(ch.is_ascii_digit() || ch == '.') {
                    return false;
                }
                let (start, end) = self.selection();
                let mut candidate = String::with_capacity(self.draft.len() + 1);
                candidate.push_str(&self.draft[..start]);
                candidate.push(ch);
                candidate.push_str(&self.draft[end..]);
                if candidate.starts_with('.') || candidate.matches('.').count() > 1 {
                    return false;
                }
                candidate
                    .split_once('.')
                    .map(|(_, decimals)| decimals.len() <= 12)
                    .unwrap_or(true)
            }
        }
    }

    fn delete_selection(&mut self) -> bool {
        let (start, end) = self.selection();
        if start == end {
            return false;
        }
        self.draft.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = start;
        true
    }

    fn prev_boundary(&self, from: usize) -> usize {
        self.draft[..from]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0)
    }

    fn next_boundary(&self, from: usize) -> usize {
        self.draft[from..]
            .char_indices()
            .nth(1)
            .map(|(index, _)| from + index)
            .unwrap_or(self.draft.len())
    }

    fn prev_word(&self, from: usize) -> usize {
        let chars: Vec<(usize, char)> = self.draft[..from].char_indices().collect();
        let mut index = chars.len();
        while index > 0 && chars[index - 1].1.is_whitespace() {
            index -= 1;
        }
        while index > 0 && !chars[index - 1].1.is_whitespace() {
            index -= 1;
        }
        chars.get(index).map(|(offset, _)| *offset).unwrap_or(from)
    }

    fn next_word(&self, from: usize) -> usize {
        let chars: Vec<(usize, char)> = self.draft[from..]
            .char_indices()
            .map(|(offset, ch)| (from + offset, ch))
            .collect();
        let mut index = 0;
        while index < chars.len() && chars[index].1.is_whitespace() {
            index += 1;
        }
        while index < chars.len() && !chars[index].1.is_whitespace() {
            index += 1;
        }
        chars
            .get(index)
            .map(|(offset, _)| *offset)
            .unwrap_or(self.draft.len())
    }

    fn move_to(&mut self, index: usize, extend: bool) {
        let index = index.min(self.draft.len());
        if !extend {
            self.anchor = index;
        }
        self.cursor = index;
    }

    fn move_left(&mut self, extend: bool, word: bool) {
        let (start, end) = self.selection();
        if !extend && start != end {
            self.cursor = start;
            self.anchor = start;
            return;
        }
        let target = if self.cursor == 0 {
            0
        } else if word {
            self.prev_word(self.cursor)
        } else {
            self.prev_boundary(self.cursor)
        };
        self.move_to(target, extend);
    }

    fn move_right(&mut self, extend: bool, word: bool) {
        let (start, end) = self.selection();
        if !extend && start != end {
            self.cursor = end;
            self.anchor = end;
            return;
        }
        let target = if self.cursor >= self.draft.len() {
            self.draft.len()
        } else if word {
            self.next_word(self.cursor)
        } else {
            self.next_boundary(self.cursor)
        };
        self.move_to(target, extend);
    }

    fn delete_backward(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = if word {
            self.prev_word(self.cursor)
        } else {
            self.prev_boundary(self.cursor)
        };
        self.draft.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.anchor = start;
        true
    }

    fn delete_forward(&mut self, word: bool) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.cursor >= self.draft.len() {
            return false;
        }
        let end = if word {
            self.next_word(self.cursor)
        } else {
            self.next_boundary(self.cursor)
        };
        self.draft.replace_range(self.cursor..end, "");
        true
    }
}

/// Reusable single-line text input: draft, selection, caret, arrow/Home/End movement,
/// select-all, copy/cut/paste, click-to-place-caret and mode-specific filtering.
#[derive(Clone)]
pub struct TextInput {
    inner: Rc<RefCell<TextInputState>>,
}

impl TextInput {
    pub fn new(focus: FocusHandle, placeholder: impl Into<String>, mode: InputMode) -> Self {
        Self {
            inner: Rc::new(RefCell::new(TextInputState {
                focus,
                draft: String::new(),
                cursor: 0,
                anchor: 0,
                placeholder: placeholder.into(),
                mode,
                last_line: None,
                dragging: false,
            })),
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.set_text(text);
        self
    }

    pub fn text(&self) -> String {
        self.inner.borrow().draft.clone()
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        let mut state = self.inner.borrow_mut();
        state.draft = text.into();
        state.cursor = state.draft.len();
        state.anchor = state.cursor;
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.inner.borrow().focus.clone()
    }

    pub fn handle_key(&mut self, event: &KeyDownEvent, cx: &App) -> InputOutcome {
        let keystroke = &event.keystroke;
        let secondary = keystroke.modifiers.secondary(cx);
        let shift = keystroke.modifiers.shift;
        let word = keystroke.modifiers.control || keystroke.modifiers.platform;
        let key = keystroke.key.as_str();
        let mut state = self.inner.borrow_mut();
        if secondary {
            if key.eq_ignore_ascii_case("a") {
                state.anchor = 0;
                state.cursor = state.draft.len();
                return InputOutcome {
                    changed: true,
                    ..Default::default()
                };
            }
            if key.eq_ignore_ascii_case("c") {
                let (start, end) = state.selection();
                if start < end {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        state.draft[start..end].to_string(),
                    ));
                }
                return InputOutcome::default();
            }
            if key.eq_ignore_ascii_case("x") {
                let (start, end) = state.selection();
                if start < end {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        state.draft[start..end].to_string(),
                    ));
                    state.draft.replace_range(start..end, "");
                    state.cursor = start;
                    state.anchor = start;
                    return InputOutcome {
                        changed: true,
                        ..Default::default()
                    };
                }
                return InputOutcome::default();
            }
            if key.eq_ignore_ascii_case("v") {
                let changed = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .map(|text| state.insert_text(&text))
                    .unwrap_or(false);
                return InputOutcome {
                    changed,
                    ..Default::default()
                };
            }
        }
        match key {
            "left" => state.move_left(shift, word),
            "right" => state.move_right(shift, word),
            "home" => state.move_to(0, shift),
            "end" => {
                let len = state.draft.len();
                state.move_to(len, shift);
            }
            "backspace" => {
                let changed = state.delete_backward(word);
                return InputOutcome {
                    changed,
                    ..Default::default()
                };
            }
            "delete" => {
                let changed = state.delete_forward(word);
                return InputOutcome {
                    changed,
                    ..Default::default()
                };
            }
            "escape" => {
                return InputOutcome {
                    cancelled: true,
                    ..Default::default()
                };
            }
            "enter" => {
                return InputOutcome {
                    submitted: true,
                    ..Default::default()
                };
            }
            "up" | "down" => {}
            _ => {
                if event.prefer_character_input
                    || (!keystroke.modifiers.control && !keystroke.modifiers.platform)
                {
                    let changed = keystroke
                        .key_char
                        .as_deref()
                        .map(|text| state.insert_text(text))
                        .unwrap_or(false);
                    return InputOutcome {
                        changed,
                        ..Default::default()
                    };
                }
            }
        }
        InputOutcome::default()
    }
}

/// Shared styled input element. `activate_action` is invoked when the field is clicked
/// so a plugin with multiple fields can remember which one is being edited.
pub fn text_field(
    cx: &mut Context<DockView>,
    plugin_id: &'static str,
    activate_action: &'static str,
    element_id: &'static str,
    input: &TextInput,
) -> gpui::Stateful<Div> {
    let focus = input.focus_handle();
    let inner = Rc::clone(&input.inner);
    let weak = cx.weak_entity();
    let canvas = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let (draft, cursor, anchor, placeholder, focus, mode) = {
                let state = inner.borrow();
                (
                    state.draft.clone(),
                    state.cursor.min(state.draft.len()),
                    state.anchor.min(state.draft.len()),
                    state.placeholder.clone(),
                    state.focus.clone(),
                    state.mode,
                )
            };
            let _ = mode;
            let empty = draft.is_empty();
            let display = if empty { placeholder } else { draft.clone() };
            let text_color = if empty {
                color::TEXT_MUTED
            } else {
                color::TEXT_PRIMARY
            };
            // Do not rely on the inherited window text style here: canvas painting has
            // its own style stack, which otherwise falls back to a much larger default font.
            let font_size = font::SUBTITLE_SIZE;
            let line_height = px(14.0);
            let run = TextRun {
                len: display.len(),
                font: gpui::Font {
                    weight: font::PILL_WEIGHT,
                    ..gpui::font(font::PILL_FAMILY)
                },
                color: text_color.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(SharedString::from(display), font_size, &[run], None);
            let top = bounds.top() + px((f32::from(bounds.size.height) - f32::from(line_height)).max(0.0) / 2.0);
            let origin = point(bounds.left(), top);
            let (start, end) = if anchor <= cursor {
                (anchor, cursor)
            } else {
                (cursor, anchor)
            };
            if start < end && !empty {
                let x1 = bounds.left() + line.x_for_index(start);
                let x2 = bounds.left() + line.x_for_index(end);
                window.paint_quad(fill(
                    Bounds::from_corners(
                        point(x1, top + px(1.)),
                        point(x2, top + line_height - px(1.)),
                    ),
                    rgba(0x60a5fa55),
                ));
            }
            let _ = line.paint(
                origin,
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            if focus.is_focused(window) {
                let caret_x = bounds.left()
                    + line.x_for_index(if empty { 0 } else { cursor });
                window.paint_quad(fill(
                    Bounds::new(
                        point(caret_x, top + px(1.)),
                        size(px(1.5), line_height - px(2.)),
                    ),
                    color::ACCENT,
                ));
            }
            inner.borrow_mut().last_line = Some(line);

            let down_inner = Rc::clone(&inner);
            let down_weak = weak.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, _phase, window, cx| {
                if event.button != MouseButton::Left || !bounds.contains(&event.position) {
                    return;
                }
                let focus = {
                    let mut state = down_inner.borrow_mut();
                    let index = state
                        .last_line
                        .as_ref()
                        .map(|line| line.closest_index_for_x(event.position.x - bounds.left()))
                        .unwrap_or(state.draft.len())
                        .min(state.draft.len());
                    state.cursor = index;
                    if !event.modifiers.shift {
                        state.anchor = index;
                    }
                    state.dragging = true;
                    state.focus.clone()
                };
                if !activate_action.is_empty() {
                    down_weak
                        .update(cx, |dock, cx| {
                            dock.plugin_action(plugin_id, activate_action, cx);
                        })
                        .ok();
                }
                window.focus(&focus, cx);
                down_weak.update(cx, |_dock, cx| cx.notify()).ok();
            });

            let move_inner = Rc::clone(&inner);
            let move_weak = weak.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, _phase, _window, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let moved = {
                    let mut state = move_inner.borrow_mut();
                    if !state.dragging {
                        return;
                    }
                    let Some(line) = state.last_line.as_ref() else {
                        return;
                    };
                    let index = line
                        .closest_index_for_x(event.position.x - bounds.left())
                        .min(state.draft.len());
                    state.cursor = index;
                    true
                };
                if moved {
                    move_weak.update(cx, |_dock, cx| cx.notify()).ok();
                }
            });

            let up_inner = Rc::clone(&inner);
            window.on_mouse_event(move |event: &MouseUpEvent, _phase, _window, _cx| {
                if event.button == MouseButton::Left {
                    up_inner.borrow_mut().dragging = false;
                }
            });
        },
    )
    .size_full()
    .text_size(px(10.5))
    .font_family(font::PILL_FAMILY);
    div()
        .id(element_id)
        .h(px(24.))
        .overflow_hidden()
        .px(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(color::ACTION_BORDER)
        .bg(color::BTN_BG)
        .cursor(CursorStyle::IBeam)
        .track_focus(&focus)
        .focus(|style| style.border_color(color::ACCENT))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
            this.plugin_key_input(plugin_id, event, cx);
        }))
        .child(canvas)
}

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

struct TextTooltip(SharedString);

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut gpui::Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(radius::MENUITEM)
            .bg(color::MENU_BG)
            .border_1()
            .border_color(color::MENU_BORDER)
            .font_family(font::FAMILY)
            .text_size(font::MENU_SIZE)
            .text_color(color::TEXT_PRIMARY)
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
    if !tooltip.is_empty() {
        button = button.tooltip(move |_window, cx| {
            cx.new(|_| TextTooltip(tooltip.clone())).into()
        });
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

/// Draw time-positioned sample series.
///
/// The chart displays the sample stream delayed by one sample interval, fades old data
/// at the left horizon, and eases the segment at the right edge.
pub fn chart(series: Vec<ChartSeries>, height: f32) -> AnyElement {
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
                let top = bounds.origin.y + px(2.);
                let bottom = bounds.origin.y + bounds.size.height - px(2.);
                let width = f32::from(right - left);
                let height = f32::from(bottom - top);
                let now = Instant::now();
                let display_time = now.checked_sub(SAMPLE_INTERVAL).unwrap_or(now);
                let span =
                    (HISTORY_LEN.saturating_sub(1) as f32 * SAMPLE_INTERVAL.as_secs_f32()).max(0.001);
                for fraction in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
                    let y = bottom - px(height * fraction);
                    window.paint_quad(fill(
                        Bounds::new(point(left, y), size(px(width.max(1.0)), px(1.))),
                        color::GRID_LINE,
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
                            let y = bottom - px(height * (prev_value.clamp(0.0, 100.0) / 100.0));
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
        ).size_full())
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
                        .text_color(color::TEXT_MUTED)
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
