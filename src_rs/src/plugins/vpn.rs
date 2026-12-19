use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context};
use serde_json::Value;

use super::vpn_client::{ClientView, VpnClient};
use super::vpn_nord::Nord;
use super::vpn_openvpn::OpenVpn;
use super::vpn_warp::Warp;

use crate::plugin::{ActionSpec, Header, MenuEntry, PillControl, Plugin, Status};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone)]
struct ProfileRow {
    client: String,
    profile: String,
    label: String,
}

struct VpnState {
    views: Vec<ClientView>,
    profiles: Vec<ProfileRow>,
    public_ip: String,
    ip_error: String,
    ip_hidden: bool,
    footer_ip_hidden: bool,
    notice: Option<(String, Instant)>,
}

impl Default for VpnState {
    fn default() -> Self {
        Self {
            views: Vec::new(),
            profiles: Vec::new(),
            public_ip: String::new(),
            ip_error: String::new(),
            ip_hidden: false,
            footer_ip_hidden: false,
            notice: None,
        }
    }
}

enum VpnCommand {
    Refresh,
    Connect { client: String, profile: String },
    Disconnect { client: String },
    Apply(String),
    DisconnectAll,
}

pub struct VpnPlugin {
    state: Arc<Mutex<VpnState>>,
    tx: mpsc::Sender<VpnCommand>,
    selected: usize,
}

impl VpnPlugin {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(VpnState::default()));
        let (tx, rx) = mpsc::channel::<VpnCommand>();
        let ip_trigger = Arc::new(AtomicBool::new(true));
        let ip_state = Arc::clone(&state);
        let ip_trigger_thread = Arc::clone(&ip_trigger);
        std::thread::Builder::new()
            .name("vpn-public-ip".into())
            .spawn(move || {
                let mut last = Instant::now();
                loop {
                    let should_fetch = ip_trigger_thread.swap(false, Ordering::Relaxed)
                        || last.elapsed() > Duration::from_secs(60);
                    if should_fetch {
                        last = Instant::now();
                        let (address, error) = fetch_public_ip();
                        if let Ok(mut state) = ip_state.lock() {
                            state.public_ip = address;
                            state.ip_error = error;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            })
            .ok();

        let worker_state = Arc::clone(&state);
        let worker_trigger = Arc::clone(&ip_trigger);
        std::thread::Builder::new()
            .name("vpn-worker".into())
            .spawn(move || {
                let mut clients = open_clients();
                let mut previous = Vec::new();
                loop {
                    let mut notice = None;
                    match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(VpnCommand::Refresh) => {
                            for client in &mut clients {
                                client.refresh();
                            }
                        }
                        Ok(VpnCommand::Connect { client, profile }) => {
                            for other in clients.iter_mut() {
                                if other.id() != client {
                                    let _ = other.disconnect();
                                }
                            }
                            notice = Some(match clients.iter_mut().find(|item| item.id() == client) {
                                Some(target) => target.connect(&profile),
                                None => Err(format!("unknown vpn {client}")),
                            });
                        }
                        Ok(VpnCommand::Disconnect { client }) => {
                            notice = Some(match clients.iter_mut().find(|item| item.id() == client) {
                                Some(target) => target.disconnect(),
                                None => Err(format!("unknown vpn {client}")),
                            });
                        }
                        Ok(VpnCommand::Apply(action)) => {
                            for client in &mut clients {
                                match client.apply(&action) {
                                    Ok(true) => break,
                                    Ok(false) => {}
                                    Err(error) => {
                                        notice = Some(Err(error));
                                        break;
                                    }
                                }
                            }
                        }
                        Ok(VpnCommand::DisconnectAll) => {
                            for client in &mut clients {
                                let _ = client.disconnect();
                            }
                            notice = Some(Ok(()));
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let (views, profiles) = publish(&mut clients);
                    let connected = connected_titles(&views);
                    let changed = connected != previous;
                    previous = connected;
                    if let Ok(mut state) = worker_state.lock() {
                        if let Some(message) = views.iter().find_map(|view| view.message.clone()) {
                            state.notice = Some((message, Instant::now()));
                        }
                        state.views = views;
                        state.profiles = profiles;
                        if let Some(outcome) = notice {
                            state.notice = Some(match outcome {
                                Ok(()) => ("Action requested".into(), Instant::now()),
                                Err(error) => (format!("Action failed: {error}"), Instant::now()),
                            });
                        }
                        if let Some((_, at)) = &state.notice {
                            if at.elapsed() > Duration::from_secs(7) {
                                state.notice = None;
                            }
                        }
                    }
                    if changed {
                        worker_trigger.store(true, Ordering::Relaxed);
                    }
                }
            })
            .ok();

        Self {
            state,
            tx,
            selected: 0,
        }
    }

    fn current_row(&self) -> Option<ProfileRow> {
        let state = self.state.lock().ok()?;
        state.profiles.get(self.selected).cloned()
    }

    fn selected_connected(&self) -> bool {
        let Some(row) = self.current_row() else {
            return false;
        };
        let Ok(state) = self.state.lock() else {
            return false;
        };
        row_connected(&state.views, &row)
    }
}

fn open_clients() -> Vec<Box<dyn VpnClient>> {
    vec![
        Box::new(Warp::new()),
        Box::new(Nord::new()),
        Box::new(OpenVpn::new()),
    ]
}

fn publish(clients: &mut [Box<dyn VpnClient>]) -> (Vec<ClientView>, Vec<ProfileRow>) {
    let mut views = Vec::new();
    let mut profiles = Vec::new();
    for client in clients {
        let view = client.poll();
        for profile in &view.profiles {
            profiles.push(ProfileRow {
                client: view.id.clone(),
                profile: profile.id.clone(),
                label: profile.label.clone(),
            });
        }
        views.push(view);
    }
    (views, profiles)
}

fn connected_titles(views: &[ClientView]) -> Vec<String> {
    views
        .iter()
        .filter(|view| view.state == "Connected")
        .map(|view| view.title.clone())
        .collect()
}

fn row_connected(views: &[ClientView], row: &ProfileRow) -> bool {
    let Some(view) = views.iter().find(|view| view.id == row.client) else {
        return false;
    };
    view.state == "Connected"
        && (view.active_profile.is_empty() || view.active_profile.eq_ignore_ascii_case(&row.profile))
}

fn install_hint(views: &[ClientView]) -> String {
    let names: Vec<&str> = views.iter().map(|view| view.product.as_str()).collect();
    match names.as_slice() {
        [] => "No VPN installed".into(),
        [one] => format!("Install {one}"),
        [first, second] => format!("Install {first} or {second}"),
        many => {
            let last = many[many.len() - 1];
            let rest = many[..many.len() - 1].join(", ");
            format!("Install {rest}, or {last}")
        }
    }
}

impl Plugin for VpnPlugin {
    fn id(&self) -> &'static str {
        "vpn"
    }
    fn name(&self) -> &'static str {
        "VPN"
    }
    fn icon(&self) -> &'static str {
        "shield"
    }
    fn priority(&self) -> i32 {
        5
    }

    fn header(&self) -> Header {
        let Ok(state) = self.state.lock() else {
            return Header::default();
        };
        if state.views.is_empty() {
            return Header {
                label: "VPN ...".into(),
                status: Some(Status::Muted),
                ..Default::default()
            };
        }
        let connecting = state.views.iter().any(|view| view.state == "Connecting");
        let (label, status_color) = if let Some(title) = state
            .views
            .iter()
            .find(|view| view.state == "Connected")
            .map(|view| view.header.clone())
        {
            (title, Status::Success)
        } else if connecting {
            ("VPN ...".into(), Status::Warning)
        } else {
            ("VPN off".into(), Status::Muted)
        };
        let subtext = if state.footer_ip_hidden {
            String::new()
        } else if state.ip_hidden && !state.public_ip.is_empty() {
            format!("IP: {}", mask_ip(&state.public_ip))
        } else if !state.public_ip.is_empty() {
            format!("IP: {}", state.public_ip)
        } else if !state.ip_error.is_empty() {
            "IP: unavailable".into()
        } else {
            "IP: checking...".into()
        };
        Header {
            label,
            status: Some(status_color),
            subtext,
            subtext_value: if state.footer_ip_hidden || state.ip_hidden {
                String::new()
            } else {
                state.public_ip.clone()
            },
            subtext_control: if state.footer_ip_hidden || state.public_ip.is_empty() {
                None
            } else {
                Some(PillControl {
                    action: "toggle_ip",
                    icon: if state.ip_hidden { "eye-off" } else { "eye" },
                    tooltip: if state.ip_hidden {
                        "Show IP address"
                    } else {
                        "Hide IP address"
                    }
                    .into(),
                    color: color::TEXT_SECONDARY(),
                })
            },
            ..Default::default()
        }
    }

    fn tile_title(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return "VPN".into();
        };
        if state.views.is_empty() {
            return "VPN".into();
        }
        if !state.views.iter().any(|view| view.installed) {
            return "No VPN installed".into();
        }
        let connected = connected_titles(&state.views);
        if !connected.is_empty() {
            return connected.join(" · ");
        }
        if state.views.iter().any(|view| view.state == "Connecting") {
            "Connecting...".into()
        } else {
            "VPN".into()
        }
    }

    fn tile_subtitle(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return String::new();
        };
        if state.views.is_empty() {
            return "Checking...".into();
        }
        let mut subtitle = if state.views.iter().any(|view| view.installed) {
            String::new()
        } else {
            install_hint(&state.views)
        };
        if let Some((notice, at)) = &state.notice {
            if at.elapsed() < Duration::from_secs(7) {
                subtitle = if subtitle.is_empty() {
                    notice.clone()
                } else {
                    format!("{subtitle}  ·  {notice}")
                };
            }
        }
        subtitle
    }

    fn tile_status(&self) -> Status {
        let Ok(state) = self.state.lock() else {
            return Status::Muted;
        };
        if state.views.is_empty() || !state.views.iter().any(|view| view.installed) {
            Status::Muted
        } else if state.views.iter().any(|view| view.state == "Connected") {
            Status::Success
        } else if state.views.iter().any(|view| view.state == "Connecting") {
            Status::Warning
        } else {
            Status::Muted
        }
    }

    fn actions(&self) -> Vec<ActionSpec> {
        let has_ip = self
            .state
            .lock()
            .map(|s| !s.public_ip.is_empty())
            .unwrap_or(false);
        vec![
            ActionSpec::enabled("disconnect_all", "close", "Disconnect all"),
            if has_ip {
                ActionSpec::enabled("copy_ip", "copy", "Copy public IP")
            } else {
                ActionSpec::disabled("copy_ip", "copy", "Copy public IP")
            },
        ]
    }

    fn primary(&mut self, _cx: &mut Context<DockView>) {}

    fn perform(&mut self, action: &str, cx: &mut Context<DockView>) {
        match action {
            "refresh" | "refresh_profiles" => {
                let _ = self.tx.send(VpnCommand::Refresh);
            }
            "profile_next" | "profile_prev" => {
                let len = self.state.lock().map(|s| s.profiles.len()).unwrap_or(0);
                if len > 0 {
                    if action == "profile_next" {
                        self.selected = (self.selected + 1) % len;
                    } else {
                        self.selected = (self.selected + len - 1) % len;
                    }
                }
            }
            "toggle_profile" => {
                let Some(row) = self.current_row() else {
                    return;
                };
                let command = if self.selected_connected() {
                    VpnCommand::Disconnect {
                        client: row.client,
                    }
                } else {
                    VpnCommand::Connect {
                        client: row.client,
                        profile: row.profile,
                    }
                };
                let _ = self.tx.send(command);
            }
            "disconnect_all" => {
                let _ = self.tx.send(VpnCommand::DisconnectAll);
            }
            "toggle_ip" => {
                if let Ok(mut state) = self.state.lock() {
                    state.ip_hidden = !state.ip_hidden;
                }
            }
            "toggle_footer_ip" => {
                if let Ok(mut state) = self.state.lock() {
                    state.footer_ip_hidden = !state.footer_ip_hidden;
                }
            }
            "copy_ip" => {
                if let Ok(state) = self.state.lock() {
                    if !state.public_ip.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(state.public_ip.clone()));
                    }
                }
            }
            _ if let Some(client) = action.strip_prefix("connect:") => {
                let _ = self.tx.send(VpnCommand::Connect {
                    client: client.to_string(),
                    profile: client.to_string(),
                });
            }
            _ if let Some(client) = action.strip_prefix("disconnect:") => {
                let _ = self.tx.send(VpnCommand::Disconnect {
                    client: client.to_string(),
                });
            }
            _ => {
                let _ = self.tx.send(VpnCommand::Apply(action.to_string()));
            }
        }
    }

    fn dropdown(&self, key: &str) -> Vec<MenuEntry> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        state
            .views
            .iter()
            .find_map(|view| {
                view.dropdowns
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, entries)| entries.clone())
            })
            .unwrap_or_default()
    }

    fn menu(&self) -> Vec<MenuEntry> {
        let (ip_hidden, footer_hidden, client_items) = self
            .state
            .lock()
            .map(|state| {
                (
                    state.ip_hidden,
                    state.footer_ip_hidden,
                    state
                        .views
                        .iter()
                        .flat_map(|view| view.menu.clone())
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or((false, false, Vec::new()));
        let mut items = vec![
            MenuEntry::new("Refresh", "refresh"),
            MenuEntry::new(
                if ip_hidden {
                    "Show IP address"
                } else {
                    "Hide IP address"
                },
                "toggle_ip",
            ),
            MenuEntry::new(
                if footer_hidden {
                    "Show IP in footer"
                } else {
                    "Hide IP from footer"
                },
                "toggle_footer_ip",
            ),
            MenuEntry::separator(),
        ];
        items.extend(client_items);
        items.push(MenuEntry::separator());
        items.push(MenuEntry::new("Disconnect all", "disconnect_all"));
        items
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let (ip_text, profile_text, connected, controls) = {
            let Ok(state) = self.state.lock() else {
                return gpui::div().into_any_element();
            };
            let ip_text = if !state.public_ip.is_empty() {
                if state.ip_hidden {
                    format!("Public IP: {}", mask_ip(&state.public_ip))
                } else {
                    format!("Public IP: {}", state.public_ip)
                }
            } else if !state.ip_error.is_empty() {
                "Public IP lookup failed".into()
            } else {
                "Public IP: checking...".into()
            };
            let row = state.profiles.get(self.selected);
            let profile_text = row
                .map(|row| row.label.clone())
                .unwrap_or_else(|| "No profiles".into());
            let connected = row.is_some_and(|row| row_connected(&state.views, row));
            let controls = row
                .and_then(|row| state.views.iter().find(|view| view.id == row.client))
                .map(|view| view.controls.clone())
                .unwrap_or_default();
            (ip_text, profile_text, connected, controls)
        };
        let profile_selector = widgets::previous_next_selector(
            cx,
            "vpn",
            "profile_prev",
            "profile_next",
            gpui::div()
                .max_w(gpui::px(150.))
                .overflow_hidden()
                .text_size(gpui::px(10.))
                .text_color(color::TEXT_PRIMARY())
                .child(profile_text)
                .into_any_element(),
            widgets::NavigationIcon::Svg("chevron-left"),
            widgets::NavigationIcon::Svg("chevron-right"),
        );
        let mut control_row = gpui::div()
            .w_full()
            .flex()
            .justify_end()
            .items_center()
            .gap(gpui::px(6.));
        for control in controls {
            control_row = control_row.child(widgets::menu_button(
                cx,
                "vpn",
                control.key,
                control.label,
            ));
        }
        control_row = control_row.child(widgets::text_button(
            cx,
            "vpn",
            "toggle_profile",
            if connected { "Disconnect" } else { "Connect" },
            true,
        ));
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(4.))
            .pt(gpui::px(2.))
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(gpui::px(6.))
                    .child(
                        gpui::div()
                            .flex_1()
                            .min_w(gpui::px(0.))
                            .text_size(gpui::px(10.))
                            .text_color(color::TEXT_SECONDARY())
                            .child(ip_text),
                    )
                    .child(profile_selector),
            )
            .child(control_row)
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        62.0
    }
}

fn mask_ip(ip: &str) -> String {
    ip.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                '\u{2022}'
            } else {
                c
            }
        })
        .collect()
}

fn fetch_public_ip() -> (String, String) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(client) => client,
        Err(error) => return (String::new(), error.to_string()),
    };
    let sources = [
        (
            "api64.ipify.org",
            "https://api64.ipify.org?format=json",
            "json",
        ),
        (
            "Cloudflare trace",
            "https://www.cloudflare.com/cdn-cgi/trace",
            "cloudflare",
        ),
        (
            "checkip.amazonaws.com",
            "https://checkip.amazonaws.com",
            "plain",
        ),
        ("icanhazip.com", "https://icanhazip.com", "plain"),
    ];
    let mut errors = Vec::new();
    for (name, url, format) in sources {
        let result = client
            .get(url)
            .header("User-Agent", "PyroDock/0.1")
            .send()
            .and_then(|response| response.error_for_status())
            .and_then(|response| response.text())
            .map_err(|error| error.to_string());
        match result.and_then(|body| parse_public_ip(&body, format)) {
            Ok(ip) => return (ip.to_string(), String::new()),
            Err(error) => errors.push(format!("{name}: {error}")),
        }
    }
    (
        String::new(),
        format!("All public IP sources failed: {}", errors.join("; ")),
    )
}

fn parse_public_ip(body: &str, format: &str) -> Result<IpAddr, String> {
    let address = match format {
        "json" => serde_json::from_str::<Value>(body)
            .ok()
            .and_then(|value| value.get("ip").and_then(Value::as_str).map(str::to_string)),
        "cloudflare" => body
            .lines()
            .find_map(|line| line.strip_prefix("ip="))
            .map(str::to_string),
        _ => Some(body.trim().to_string()),
    }
    .ok_or_else(|| "response did not contain an IP address".to_string())?;
    address
        .parse::<IpAddr>()
        .map_err(|error| format!("invalid address: {error}"))
}

#[cfg(test)]
mod public_ip_tests {
    use super::parse_public_ip;
    use std::net::IpAddr;

    #[test]
    fn parses_cloudflare_trace_ip() {
        assert_eq!(
            parse_public_ip("fl=abc\nip=2001:db8::1\n", "cloudflare").unwrap(),
            "2001:db8::1".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn rejects_invalid_public_ip() {
        assert!(parse_public_ip("ip=not-an-ip\n", "cloudflare").is_err());
    }
}
