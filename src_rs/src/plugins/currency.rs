use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context, CursorStyle, FocusHandle, KeyDownEvent, MouseButton};
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;

use crate::config::Config;
use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

const CURRENCY_API_URL: &str = "https://api.frankfurter.dev/v2";

#[derive(Default)]
struct CurrencyState {
    currencies: BTreeMap<String, String>,
    currency_list_error: String,
    rate: Option<Decimal>,
    rate_error: String,
    from: String,
    to: String,
    amount: Option<Decimal>,
    result: String,
    copy_value: String,
    request_id: u64,
    loaded: bool,
}

pub struct CurrencyPlugin {
    config: Rc<std::cell::RefCell<Config>>,
    state: Arc<Mutex<CurrencyState>>,
    focus_handle: FocusHandle,
    draft: String,
}

impl CurrencyPlugin {
    pub fn new(config: Rc<std::cell::RefCell<Config>>, focus_handle: FocusHandle) -> Self {
        let (from, to, amount) = {
            let config = config.borrow();
            (
                configured_currency(config.get_scoped("currency", "from")),
                configured_currency(config.get_scoped("currency", "to")),
                configured_amount(config.get_scoped("currency", "amount")),
            )
        };
        let state = Arc::new(Mutex::new(CurrencyState {
            from,
            to,
            amount,
            ..Default::default()
        }));
        let draft = amount.map(format_amount_plain).unwrap_or_default();
        let plugin = Self {
            config,
            state: Arc::clone(&state),
            focus_handle,
            draft,
        };
        load_currencies(Arc::clone(&state));
        request_rate(Arc::clone(&state));

        // Periodic rate refresh (15 minutes).
        let refresh_state = Arc::clone(&state);
        thread::Builder::new()
            .name("currency-refresh".into())
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(15 * 60));
                    request_rate(Arc::clone(&refresh_state));
                }
            })
            .ok();
        plugin
    }

    fn selected_source(&self) -> String {
        self.state.lock().map(|s| s.from.clone()).unwrap_or_default()
    }
}

impl Plugin for CurrencyPlugin {
    fn id(&self) -> &'static str {
        "currency"
    }
    fn name(&self) -> &'static str {
        "Currency"
    }
    fn icon(&self) -> &'static str {
        "globe"
    }
    fn priority(&self) -> i32 {
        20
    }

    fn header(&self) -> Header {
        let Ok(state) = self.state.lock() else {
            return Header::default();
        };
        let success = state.rate.is_some() && state.amount.is_some();
        let mut currency = if !state.result.is_empty() {
            state.copy_value.clone()
        } else if state.from.is_empty() && state.to.is_empty() && state.amount.is_none() {
            String::new()
        } else if !state.currency_list_error.is_empty() && state.currencies.is_empty() {
            "Currencies unavailable".into()
        } else if state.from.is_empty() || state.to.is_empty() {
            "Select currencies".into()
        } else if state.amount.is_none() {
            "Enter amount".into()
        } else if !state.rate_error.is_empty() {
            format!("{} → {} · rate unavailable", state.from, state.to)
        } else {
            format!("{} → {} · loading rate", state.from, state.to)
        };
        if currency.is_empty() {
            currency = String::new();
        }
        Header {
            label: "FX".into(),
            status: Some(if success { Status::Success } else { Status::Warning }),
            currency,
            currency_value: state.copy_value.clone(),
            ..Default::default()
        }
    }

    fn tile_title(&self) -> String {
        "Currency converter".into()
    }

    fn tile_subtitle(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return String::new();
        };
        if !state.result.is_empty() {
            return state.result.clone();
        }
        if !state.currency_list_error.is_empty() && state.currencies.is_empty() {
            "Currency list unavailable".into()
        } else if state.from.is_empty() || state.to.is_empty() {
            "Select source and target currencies".into()
        } else if state.amount.is_none() {
            "Enter an amount".into()
        } else if !state.rate_error.is_empty() {
            "Exchange rate unavailable".into()
        } else {
            "Loading exchange rate...".into()
        }
    }

    fn tile_status(&self) -> Status {
        let Ok(state) = self.state.lock() else {
            return Status::Muted;
        };
        if !state.result.is_empty() {
            Status::Success
        } else {
            Status::Warning
        }
    }

    fn actions(&self) -> Vec<ActionSpec> {
        let has_copy = self
            .state
            .lock()
            .map(|s| !s.copy_value.is_empty())
            .unwrap_or(false);
        vec![
            ActionSpec::enabled("refresh", "refresh", "Refresh currencies and rate"),
            if has_copy {
                ActionSpec::enabled("copy", "copy", "Copy converted value")
            } else {
                ActionSpec::disabled("copy", "copy", "Copy converted value")
            },
        ]
    }

    fn perform(&mut self, action: &str, cx: &mut Context<DockView>) {
        match action {
            "refresh" => {
                load_currencies(Arc::clone(&self.state));
                request_rate(Arc::clone(&self.state));
            }
            "copy" => {
                if let Ok(state) = self.state.lock() {
                    if !state.copy_value.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(state.copy_value.clone()));
                    }
                }
            }
            "from_next" | "to_next" => {
                let Some(new_currency) = next_currency(&self.state, action == "from_next") else {
                    return;
                };
                {
                    let mut state = self.state.lock().unwrap();
                    if action == "from_next" {
                        state.from = new_currency.clone();
                    } else {
                        state.to = new_currency.clone();
                    }
                }
                let key = if action == "from_next" { "from" } else { "to" };
                self.config
                    .borrow_mut()
                    .set_scoped("currency", key, Value::String(new_currency));
                request_rate(Arc::clone(&self.state));
            }
            _ if action.starts_with("select_from:") || action.starts_with("select_to:") => {
                let source = action.starts_with("select_from:");
                let code = action
                    .split_once(':')
                    .map(|(_, code)| code.to_uppercase())
                    .unwrap_or_default();
                {
                    let mut state = self.state.lock().unwrap();
                    if source {
                        state.from = code.clone();
                    } else {
                        state.to = code.clone();
                    }
                }
                self.config.borrow_mut().set_scoped(
                    "currency",
                    if source { "from" } else { "to" },
                    Value::String(code),
                );
                request_rate(Arc::clone(&self.state));
            }
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        vec![MenuEntry::new("Refresh currencies and rate", "refresh")]
    }

    fn dropdown(&self, key: &str) -> Vec<MenuEntry> {
        if key != "from" && key != "to" {
            return Vec::new();
        }
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        if state.currencies.is_empty() {
            return Vec::new();
        }
        let mut entries = vec![MenuEntry::new(
            "Select currency",
            format!("select_{key}:"),
        )];
        entries.push(MenuEntry::separator());
        entries.extend(state.currencies.iter().map(|(code, name)| {
            MenuEntry::new(format!("{code} · {name}"), format!("select_{key}:{code}"))
        }));
        entries
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let (from, to) = {
            let Ok(state) = self.state.lock() else {
                return gpui::div().into_any_element();
            };
            (
                if state.from.is_empty() {
                    "Select".to_string()
                } else {
                    state.from.clone()
                },
                if state.to.is_empty() {
                    "Select".to_string()
                } else {
                    state.to.clone()
                },
            )
        };
        let amount_text = if self.draft.is_empty() {
            "Amount".to_string()
        } else {
            self.draft.clone()
        };
        let amount_color = if self.draft.is_empty() {
            color::TEXT_MUTED
        } else {
            color::TEXT_PRIMARY
        };
        let amount_field = gpui::div()
            .id("currency-amount")
            .w(gpui::px(72.))
            .px(gpui::px(6.))
            .py(gpui::px(2.))
            .rounded(gpui::px(6.))
            .border_1()
            .border_color(color::ACTION_BORDER)
            .bg(color::BTN_BG)
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus_handle)
            .focus(|style| style.border_color(color::ACCENT))
            .text_size(gpui::px(10.5))
            .text_color(amount_color)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    cx.stop_propagation();
                    this.focus_plugin_input("currency", window, cx);
                }),
            )
            .on_key_down(cx.listener(
                |this, event: &KeyDownEvent, _window, cx| {
                    this.plugin_key_input("currency", event, cx);
                },
            ))
            .child(amount_text);
        gpui::div()
            .flex()
            .items_center()
            .gap(gpui::px(4.))
            .pt(gpui::px(2.))
            .child(amount_field)
            .child(widgets::detail_text("·", color::TEXT_MUTED))
            .child(widgets::menu_button(cx, "currency", "from", from))
            .child(widgets::detail_text("→", color::TEXT_MUTED))
            .child(widgets::menu_button(cx, "currency", "to", to))
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        34.0
    }

    fn input_focus(&self) -> Option<FocusHandle> {
        Some(self.focus_handle.clone())
    }

    fn text_input(&mut self, event: &KeyDownEvent, _cx: &mut Context<DockView>) {
        match event.keystroke.key.as_str() {
            "backspace" => {
                self.draft.pop();
            }
            "delete" => {
                self.draft.clear();
            }
            "escape" => {
                self.draft = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|state| state.amount)
                    .map(format_amount_plain)
                    .unwrap_or_default();
                return;
            }
            "enter" => return,
            _ => {
                if let Some(text) = event.keystroke.key_char.as_deref() {
                    if text.len() == 1 {
                        let ch = text.chars().next().unwrap();
                        if ch.is_ascii_digit() || ch == '.' {
                            let dot_count = self.draft.matches('.').count();
                            let decimal_digits = self
                                .draft
                                .split_once('.')
                                .map(|(_, decimals)| decimals.len())
                                .unwrap_or(0);
                            if ch != '.' || (dot_count == 0 && !self.draft.is_empty()) {
                                if ch == '.' || decimal_digits < 12 {
                                    self.draft.push(ch);
                                }
                            }
                        }
                    }
                }
            }
        }

        let parsed = if self.draft.is_empty() {
            None
        } else {
            Decimal::from_str_exact(&self.draft)
                .ok()
                .filter(|value| *value >= Decimal::ZERO)
        };
        let stored = parsed
            .map(|value| value.to_string())
            .unwrap_or_default();
        {
            let mut state = self.state.lock().unwrap();
            state.amount = parsed;
            update_conversion(&mut state);
        }
        self.config
            .borrow_mut()
            .set_scoped("currency", "amount", Value::String(stored));
        request_rate_if_needed(Arc::clone(&self.state));
    }
}

fn request_rate_if_needed(state: Arc<Mutex<CurrencyState>>) {
    let (should, from, to) = {
        let state = state.lock().unwrap();
        (
            !state.from.is_empty() && !state.to.is_empty() && state.rate.is_none(),
            state.from.clone(),
            state.to.clone(),
        )
    };
    if should {
        request_rate(state);
    } else {
        let _ = (from, to);
    }
}

fn configured_currency(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) if valid_code(s) => s.to_uppercase(),
        _ => String::new(),
    }
}

fn configured_amount(value: Option<&Value>) -> Option<Decimal> {
    match value {
        Some(Value::Bool(_)) | None => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Decimal::from_str_exact(s).ok().filter(|d| *d >= Decimal::ZERO),
        Some(Value::Number(n)) => Decimal::from_str_exact(&n.to_string())
            .ok()
            .filter(|d| *d >= Decimal::ZERO),
        _ => None,
    }
}

fn valid_code(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => chars.all(|c| c.is_ascii_alphanumeric()),
        _ => false,
    }
}

fn next_currency(state: &Arc<Mutex<CurrencyState>>, source: bool) -> Option<String> {
    let state = state.lock().ok()?;
    if state.currencies.is_empty() {
        return None;
    }
    let keys: Vec<&String> = state.currencies.keys().collect();
    let current = if source { &state.from } else { &state.to };
    let index = keys.iter().position(|k| *k == current).map(|i| i + 1).unwrap_or(0);
    Some(keys[index % keys.len()].clone())
}

fn load_currencies(state: Arc<Mutex<CurrencyState>>) {
    thread::Builder::new()
        .name("currency-list".into())
        .spawn(move || {
            let result = (|| -> Result<BTreeMap<String, String>, String> {
                let client = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(10))
                    .build()
                    .map_err(|e| e.to_string())?;
                let response = client
                    .get(format!("{CURRENCY_API_URL}/currencies"))
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| e.to_string())?;
                let payload: Value = response.json().map_err(|e| e.to_string())?;
                parse_currencies(&payload)
            })();
            let (currencies, error) = match result {
                Ok(map) => (map, String::new()),
                Err(error) => (BTreeMap::new(), error),
            };
            let should_fetch_rate = {
                let mut state = state.lock().unwrap();
                if !currencies.is_empty() {
                    state.currencies = currencies.clone();
                }
                state.currency_list_error = error;
                state.loaded = true;
                if !state.from.is_empty() && !state.currencies.contains_key(&state.from) {
                    state.from.clear();
                }
                if !state.to.is_empty() && !state.currencies.contains_key(&state.to) {
                    state.to.clear();
                }
                !state.from.is_empty() && !state.to.is_empty()
            };
            if should_fetch_rate {
                request_rate(state);
            } else {
                let mut state = state.lock().unwrap();
                update_conversion(&mut state);
            }
        })
        .ok();
}

fn request_rate(state: Arc<Mutex<CurrencyState>>) {
    let (request_id, from, to) = {
        let mut state = state.lock().unwrap();
        state.request_id += 1;
        let id = state.request_id;
        state.rate = None;
        state.rate_error.clear();
        update_conversion(&mut state);
        (id, state.from.clone(), state.to.clone())
    };
    if from.is_empty() || to.is_empty() {
        return;
    }
    thread::Builder::new()
        .name("currency-rate".into())
        .spawn(move || {
            let result = (|| -> Result<Decimal, String> {
                let client = reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(10))
                    .build()
                    .map_err(|e| e.to_string())?;
                let response = client
                    .get(format!(
                        "{CURRENCY_API_URL}/rate/{}/{}",
                        from.to_lowercase(),
                        to.to_lowercase()
                    ))
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| e.to_string())?;
                let payload: Value = response.json().map_err(|e| e.to_string())?;
                parse_rate(&payload, &from, &to)
            })();
            let mut state = state.lock().unwrap();
            if state.request_id != request_id {
                return;
            }
            match result {
                Ok(rate) => {
                    state.rate = Some(rate);
                    state.rate_error.clear();
                }
                Err(error) => {
                    state.rate = None;
                    state.rate_error = error;
                }
            }
            update_conversion(&mut state);
        })
        .ok();
}

fn update_conversion(state: &mut CurrencyState) {
    if let (Some(rate), Some(amount)) = (state.rate, state.amount) {
        if !state.from.is_empty() && !state.to.is_empty() {
            state.result = format_conversion(amount, &state.from, &state.to, rate);
            state.copy_value = format_converted_value(amount, &state.to, rate);
            return;
        }
    }
    state.result.clear();
    state.copy_value.clear();
}

fn parse_currencies(payload: &Value) -> Result<BTreeMap<String, String>, String> {
    let array = payload
        .as_array()
        .ok_or_else(|| "Currency-list response must be an array".to_string())?;
    let mut currencies = BTreeMap::new();
    for item in array {
        let Some(object) = item.as_object() else {
            continue;
        };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
        if kind != "currency" && kind != "crypto" {
            continue;
        }
        let Some(code) = object.get("iso_code").and_then(Value::as_str) else {
            continue;
        };
        if !valid_code(code) {
            continue;
        }
        let Some(name) = object.get("name") else {
            return Err(format!("Currency name for {code} must be a string"));
        };
        let Some(name) = name.as_str() else {
            return Err(format!("Currency name for {code} must be a string"));
        };
        currencies.insert(code.to_uppercase(), name.to_string());
    }
    if currencies.is_empty() {
        return Err("Currency-list response contains no currencies".into());
    }
    Ok(currencies)
}

fn parse_rate(payload: &Value, source: &str, target: &str) -> Result<Decimal, String> {
    let object = payload
        .as_object()
        .ok_or_else(|| "Exchange-rate response must be an object".to_string())?;
    let base = object.get("base").and_then(Value::as_str).unwrap_or("");
    if !base.eq_ignore_ascii_case(source) {
        return Err(format!("Exchange-rate response has an unexpected base for {source}"));
    }
    let quote = object.get("quote").and_then(Value::as_str).unwrap_or("");
    if !quote.eq_ignore_ascii_case(target) {
        return Err(format!("Exchange-rate response is missing {target}"));
    }
    let rate = object
        .get("rate")
        .and_then(Value::as_f64)
        .ok_or_else(|| "Exchange-rate response is missing a numeric rate".to_string())?;
    let decimal = Decimal::from_str_exact(&format!("{rate}"))
        .map_err(|_| "Exchange-rate response has an invalid rate".to_string())?;
    if decimal <= Decimal::ZERO {
        return Err(format!("Exchange rate for {target} is invalid"));
    }
    Ok(decimal)
}

fn format_amount(value: Decimal) -> String {
    let rounded = value.round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);
    let text = format!("{rounded:.1}");
    let (integer, fraction) = text.split_once('.').unwrap_or((&text, "0"));
    let negative = integer.starts_with('-');
    let digits = integer.trim_start_matches('-');
    let mut grouped = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{}.{}", if negative { "-" } else { "" }, grouped, fraction)
}

fn format_amount_plain(value: Decimal) -> String {
    let mut text = value.normalize().to_string();
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    text
}

fn format_conversion(amount: Decimal, source: &str, target: &str, rate: Decimal) -> String {
    let converted = amount * rate;
    format!(
        "{} {} → {} {}",
        format_amount(amount),
        source,
        format_amount(converted),
        target
    )
}

fn format_converted_value(amount: Decimal, target: &str, rate: Decimal) -> String {
    format!("{} {}", format_amount(amount * rate), target)
}

use std::str::FromStr;
