use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, ClipboardItem, Context};
use serde_json::Value;

use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone)]
struct VpnStatus {
    warp: String,
    openvpn: String,
    openvpn_profile: String,
    installed_warp: bool,
    installed_openvpn: bool,
}

impl Default for VpnStatus {
    fn default() -> Self {
        Self {
            warp: String::new(),
            openvpn: String::new(),
            openvpn_profile: String::new(),
            installed_warp: false,
            installed_openvpn: false,
        }
    }
}

#[derive(Clone)]
struct Profile {
    is_warp: bool,
    name: String,
}

#[derive(Default)]
struct VpnState {
    status: Option<VpnStatus>,
    profiles: Vec<Profile>,
    public_ip: String,
    ip_error: String,
    notice: Option<(String, Instant)>,
}

enum VpnCommand {
    Refresh,
    WarpConnect,
    WarpDisconnect,
    OpenVpnConnect(String),
    OpenVpnDisconnect,
    DisconnectAll,
    RefreshProfiles,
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
                let mut profiles_map: HashMap<String, PathBuf> = HashMap::new();
                let mut previous = VpnStatus::default();
                refresh_profiles(&mut profiles_map, &worker_state);
                loop {
                    match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(command) => {
                            let outcome = match command {
                                VpnCommand::Refresh => Ok(()),
                                VpnCommand::WarpConnect => run_warp("connect"),
                                VpnCommand::WarpDisconnect => run_warp("disconnect"),
                                VpnCommand::OpenVpnConnect(profile) => {
                                    openvpn_connect(&profile, &profiles_map)
                                }
                                VpnCommand::OpenVpnDisconnect => openvpn_disconnect_all(),
                                VpnCommand::DisconnectAll => {
                                    let _ = run_warp("disconnect");
                                    openvpn_disconnect_all()
                                }
                                VpnCommand::RefreshProfiles => {
                                    refresh_profiles(&mut profiles_map, &worker_state);
                                    Ok(())
                                }
                            };
                            let message = match outcome {
                                Ok(()) => Some(("Action requested".to_string(), Instant::now())),
                                Err(error) => Some((format!("Action failed: {error}"), Instant::now())),
                            };
                            if let Ok(mut state) = worker_state.lock() {
                                state.notice = message;
                            }
                            let _ = worker_trigger.swap(true, Ordering::Relaxed);
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let status = collect_status(&profiles_map);
                    let changed = (status.warp == "Connected") != (previous.warp == "Connected")
                        || (status.openvpn == "Connected") != (previous.openvpn == "Connected");
                    previous = status.clone();
                    if let Ok(mut state) = worker_state.lock() {
                        state.status = Some(status);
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

    fn current_profile(&self) -> Option<Profile> {
        let state = self.state.lock().ok()?;
        state.profiles.get(self.selected).cloned()
    }

    fn selected_connected(&self) -> bool {
        let Some(profile) = self.current_profile() else {
            return false;
        };
        let Ok(state) = self.state.lock() else {
            return false;
        };
        let Some(status) = &state.status else {
            return false;
        };
        if profile.is_warp {
            status.warp == "Connected"
        } else {
            status.openvpn == "Connected"
                && !status.openvpn_profile.is_empty()
                && status.openvpn_profile.eq_ignore_ascii_case(&profile.name)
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
        let Some(status) = &state.status else {
            return Header {
                label: "VPN ...".into(),
                status: Some(Status::Muted),
                ..Default::default()
            };
        };
        let (label, status) = if status.warp == "Connected" {
            ("WARP", Status::Success)
        } else if status.openvpn == "Connected" {
            ("OVPN", Status::Success)
        } else if status.warp == "Connecting" || status.openvpn == "Connecting" {
            ("VPN ...", Status::Warning)
        } else {
            ("VPN off", Status::Muted)
        };
        let subtext = if !state.public_ip.is_empty() {
            format!("IP: {}", state.public_ip)
        } else if !state.ip_error.is_empty() {
            "IP: unavailable".into()
        } else {
            "IP: checking...".into()
        };
        Header {
            label: label.into(),
            status: Some(status),
            subtext,
            subtext_value: state.public_ip.clone(),
            ..Default::default()
        }
    }

    fn tile_title(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return "VPN".into();
        };
        let Some(status) = &state.status else {
            return "VPN".into();
        };
        if !status.installed_warp && !status.installed_openvpn {
            "No VPN installed".into()
        } else {
            format!("WARP: {}", humanize(&status.warp))
        }
    }

    fn tile_subtitle(&self) -> String {
        let Ok(state) = self.state.lock() else {
            return String::new();
        };
        let Some(status) = &state.status else {
            return "Checking...".into();
        };
        let mut subtitle = if !status.installed_warp && !status.installed_openvpn {
            "Install WARP or OpenVPN".into()
        } else {
            format!("OpenVPN: {}", status.openvpn)
        };
        if let Some((notice, at)) = &state.notice {
            if at.elapsed() < Duration::from_secs(7) {
                subtitle = format!("{subtitle}  ·  {notice}");
            }
        }
        subtitle
    }

    fn tile_status(&self) -> Status {
        let Ok(state) = self.state.lock() else {
            return Status::Muted;
        };
        let Some(status) = &state.status else {
            return Status::Muted;
        };
        if !status.installed_warp && !status.installed_openvpn {
            Status::Muted
        } else if status.warp == "Connected" || status.openvpn == "Connected" {
            Status::Success
        } else if status.warp == "Connecting" {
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

    fn primary(&mut self, _cx: &mut Context<DockView>) {
        self.perform("toggle_profile", _cx);
    }

    fn perform(&mut self, action: &str, cx: &mut Context<DockView>) {
        match action {
            "refresh" => {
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
                let Some(profile) = self.current_profile() else {
                    return;
                };
                if self.selected_connected() {
                    if profile.is_warp {
                        let _ = self.tx.send(VpnCommand::WarpDisconnect);
                    } else {
                        let _ = self.tx.send(VpnCommand::OpenVpnDisconnect);
                    }
                } else if profile.is_warp {
                    let _ = self.tx.send(VpnCommand::WarpConnect);
                } else {
                    let _ = self.tx.send(VpnCommand::OpenVpnConnect(profile.name));
                }
            }
            "warp_connect" => {
                let _ = self.tx.send(VpnCommand::WarpConnect);
            }
            "warp_disconnect" => {
                let _ = self.tx.send(VpnCommand::WarpDisconnect);
            }
            "disconnect_all" => {
                let _ = self.tx.send(VpnCommand::DisconnectAll);
            }
            "copy_ip" => {
                if let Ok(state) = self.state.lock() {
                    if !state.public_ip.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(state.public_ip.clone()));
                    }
                }
            }
            "refresh_profiles" => {
                let _ = self.tx.send(VpnCommand::RefreshProfiles);
            }
            _ => {}
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        vec![
            MenuEntry::new("Refresh", "refresh"),
            MenuEntry::separator(),
            MenuEntry::new("WARP connect", "warp_connect"),
            MenuEntry::new("WARP disconnect", "warp_disconnect"),
            MenuEntry::separator(),
            MenuEntry::new("Disconnect all", "disconnect_all"),
        ]
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let (ip_text, profile_text, connected) = {
            let Ok(state) = self.state.lock() else {
                return gpui::div().into_any_element();
            };
            let ip_text = if !state.public_ip.is_empty() {
                format!("Public IP: {}", state.public_ip)
            } else if !state.ip_error.is_empty() {
                "Public IP lookup failed".into()
            } else {
                "Public IP: checking...".into()
            };
            let profile = state.profiles.get(self.selected);
            let profile_text = profile
                .map(|p| {
                    if p.is_warp {
                        "Cloudflare WARP".to_string()
                    } else {
                        format!("OVPN: {}", p.name)
                    }
                })
                .unwrap_or_else(|| "No profiles".into());
            let connected = match (profile, state.status.as_ref()) {
                (Some(profile), Some(status)) if profile.is_warp => {
                    status.warp == "Connected"
                }
                (Some(profile), Some(status)) => {
                    status.openvpn == "Connected"
                        && !status.openvpn_profile.is_empty()
                        && status.openvpn_profile.eq_ignore_ascii_case(&profile.name)
                }
                _ => false,
            };
            (ip_text, profile_text, connected)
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
                .text_color(color::TEXT_PRIMARY)
                .child(profile_text)
                .into_any_element(),
            widgets::NavigationIcon::Svg("chevron-left"),
            widgets::NavigationIcon::Svg("chevron-right"),
        );
        gpui::div()
            .flex()
            .items_center()
            .gap(gpui::px(6.))
            .pt(gpui::px(2.))
            .child(
                gpui::div()
                    .flex_1()
                    .min_w(gpui::px(0.))
                    .text_size(gpui::px(10.))
                    .text_color(color::TEXT_SECONDARY)
                    .child(ip_text),
            )
            .child(profile_selector)
            .child(widgets::text_button(
                cx,
                "vpn",
                "toggle_profile",
                if connected { "Disconnect" } else { "Connect" },
                true,
            ))
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        34.0
    }
}

fn humanize(state: &str) -> String {
    match state {
        "Connecting" => "Connecting...".into(),
        "not_installed" => "not installed".into(),
        other => other.to_string(),
    }
}

fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
}

fn run_process(program: &Path, args: &[&str], timeout_secs: u64) -> Result<std::process::Output, String> {
    let mut command = Command::new(program);
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut command);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child.wait_with_output().map_err(|e| e.to_string());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{} timed out", program.display()));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn find_warp_cli() -> Option<PathBuf> {
    [
        r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe",
        r"C:\Program Files (x86)\Cloudflare\Cloudflare WARP\warp-cli.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn find_openvpn_gui() -> Option<PathBuf> {
    [
        r"C:\Program Files\OpenVPN\bin\openvpn-gui.exe",
        r"C:\Program Files (x86)\OpenVPN\bin\openvpn-gui.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

fn run_warp(action: &str) -> Result<(), String> {
    let cli = find_warp_cli().ok_or_else(|| "Cloudflare WARP CLI is not installed".to_string())?;
    let output = run_process(&cli, &[action], 10)?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
            .or_else(|_e| {
                let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if out.is_empty() {
                    Err(format!("warp-cli {action} failed"))
                } else {
                    Err(out)
                }
            })
    }
}

fn warp_status() -> String {
    let Some(cli) = find_warp_cli() else {
        return "not_installed".into();
    };
    if let Ok(output) = run_process(&cli, &["--json", "status"], 4) {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if !text.trim().is_empty() {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    let status = value.get("status");
                    if let Some(Value::Object(map)) = status {
                        if let Some(key) = map.keys().next() {
                            return key.clone();
                        }
                    }
                    if let Some(Value::String(s)) = status {
                        if !s.is_empty() {
                            return s.clone();
                        }
                    }
                }
            }
        }
    }
    match run_process(&cli, &["status"], 4) {
        Ok(output) => {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
            .to_lowercase();
            if text.contains("connected") && !text.contains("disconnected") {
                "Connected".into()
            } else if text.contains("connecting") {
                "Connecting".into()
            } else if text.contains("disconnected") {
                "Disconnected".into()
            } else if output.status.success() {
                "Unknown".into()
            } else {
                "error".into()
            }
        }
        Err(_) => "error".into(),
    }
}

fn openvpn_running() -> bool {
    let mut command = Command::new("tasklist");
    command.args(["/FI", "IMAGENAME eq openvpn.exe", "/NH"]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_window(&mut command);
    match command.output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout)
            .to_lowercase()
            .contains("openvpn.exe"),
        Err(_) => false,
    }
}

fn parse_json_object(value: &Value) -> Option<Value> {
    match value {
        Value::Object(_) => Some(value.clone()),
        Value::String(s) => serde_json::from_str::<Value>(s)
            .ok()
            .filter(|v| v.is_object()),
        _ => None,
    }
}

fn read_connect_profiles() -> HashMap<String, PathBuf> {
    let mut result = HashMap::new();
    let Ok(appdata) = std::env::var("APPDATA") else {
        return result;
    };
    let base = PathBuf::from(appdata).join("OpenVPN Connect");
    let cfg_path = base.join("config.json");
    let profiles_dir = base.join("profiles");
    if !cfg_path.is_file() || !profiles_dir.is_dir() {
        return result;
    }
    let Ok(root) = std::fs::read_to_string(&cfg_path).and_then(|s| {
        serde_json::from_str::<Value>(&s).map_err(|e| std::io::Error::other(e.to_string()))
    }) else {
        return result;
    };
    let Some(persisted) = root.get("persist:root").and_then(parse_json_object) else {
        return result;
    };
    let Some(status) = persisted.get("status").and_then(parse_json_object) else {
        return result;
    };
    let Some(profiles) = status.get("profiles").and_then(parse_json_object) else {
        return result;
    };
    if let Some(object) = profiles.as_object() {
        for (uid, entry) in object {
            let Some(entry) = parse_json_object(entry) else {
                continue;
            };
            let ovpn_path = profiles_dir.join(format!("{uid}.ovpn"));
            if !ovpn_path.is_file() {
                continue;
            }
            let display = entry
                .get("profileDisplayName")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    entry
                        .get("profileName")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                })
                .unwrap_or(uid);
            result.insert(display.trim().to_string(), ovpn_path);
        }
    }
    result
}

fn discover_profiles() -> HashMap<String, PathBuf> {
    let mut profiles = read_connect_profiles();
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files\OpenVPN\config"),
        PathBuf::from(r"C:\Program Files\OpenVPN\config-auto"),
        PathBuf::from(r"C:\Program Files (x86)\OpenVPN\config"),
    ];
    if let Ok(home) = std::env::var("USERPROFILE") {
        let home = PathBuf::from(home);
        candidates.insert(0, home.join("OpenVPN").join("config"));
        candidates.insert(1, home.join("Documents").join("OpenVPN").join("config"));
    }
    let mut seen: Vec<String> = profiles.values().map(|p| stem(p)).collect();
    for folder in candidates {
        collect_ovpn_files(&folder, &mut profiles, &mut seen);
    }
    profiles
}

fn collect_ovpn_files(
    folder: &Path,
    profiles: &mut HashMap<String, PathBuf>,
    seen: &mut Vec<String>,
) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_ovpn_files(&path, profiles, seen);
        } else if path.extension().and_then(|e| e.to_str()) == Some("ovpn") {
            let name = stem(&path);
            if !profiles.contains_key(&name) && !seen.iter().any(|s| s.eq_ignore_ascii_case(&name)) {
                profiles.insert(name.clone(), path);
                seen.push(name);
            }
        }
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string()
}

fn refresh_profiles(profiles_map: &mut HashMap<String, PathBuf>, state: &Arc<Mutex<VpnState>>) {
    *profiles_map = discover_profiles();
    let mut names: Vec<String> = profiles_map.keys().cloned().collect();
    names.sort_by_key(|s| s.to_lowercase());
    let mut profiles = vec![Profile {
        is_warp: true,
        name: "Cloudflare WARP".into(),
    }];
    profiles.extend(names.into_iter().map(|name| Profile {
        is_warp: false,
        name,
    }));
    if let Ok(mut state) = state.lock() {
        state.profiles = profiles;
    }
}

fn collect_status(profiles_map: &HashMap<String, PathBuf>) -> VpnStatus {
    let ovpn_running = openvpn_running();
    let active = if ovpn_running {
        active_openvpn_profile(profiles_map)
    } else {
        String::new()
    };
    VpnStatus {
        warp: warp_status(),
        openvpn: if ovpn_running {
            "Connected".into()
        } else {
            "Disconnected".into()
        },
        openvpn_profile: active,
        installed_warp: find_warp_cli().is_some(),
        installed_openvpn: find_openvpn_gui().is_some(),
    }
}

fn log_is_connected(text: &str) -> bool {
    let lower = text.to_lowercase();
    let connected = lower.rfind("connected,success");
    let init = lower.rfind("initialization sequence completed");
    let exiting = lower.rfind("exiting");
    let auth_failed = lower.rfind("auth_failed");
    let fatal = lower.rfind("fatal error");
    let _after = |index: usize| {
        index > exiting.unwrap_or(0)
            && index > auth_failed.unwrap_or(0)
            && index > fatal.unwrap_or(0)
    };
    // The Python implementation uses rfind with "not found" == -1; a marker that
    // only appears before the bad markers is still a failed connection.
    let bad = [exiting, auth_failed, fatal].into_iter().flatten().max();
    let good = [connected, init].into_iter().flatten().max();
    match (good, bad) {
        (Some(good), Some(bad)) => good > bad,
        (Some(_), None) => true,
        _ => false,
    }
}

fn active_openvpn_profile(profiles_map: &HashMap<String, PathBuf>) -> String {
    let Ok(home) = std::env::var("USERPROFILE") else {
        return String::new();
    };
    let log_dir = PathBuf::from(home).join("OpenVPN").join("log");
    let Ok(entries) = std::fs::read_dir(&log_dir) else {
        return String::new();
    };
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("log"))
        .filter_map(|p| {
            let modified = std::fs::metadata(&p).ok()?.modified().ok()?;
            Some((modified, p))
        })
        .collect();
    logs.sort_by(|a, b| b.0.cmp(&a.0));
    if logs.is_empty() {
        return String::new();
    }
    let mut chosen = None;
    for (_, log) in &logs {
        if let Ok(text) = std::fs::read_to_string(log) {
            if log_is_connected(&text) {
                chosen = Some(log.clone());
                break;
            }
        }
    }
    let chosen = chosen.unwrap_or_else(|| logs[0].1.clone());
    let config_name = stem(&chosen);
    for (display, path) in profiles_map {
        if stem(path).eq_ignore_ascii_case(&config_name) {
            return display.clone();
        }
    }
    config_name
}

fn openvpn_connect(profile: &str, profiles_map: &HashMap<String, PathBuf>) -> Result<(), String> {
    let exe = find_openvpn_gui().ok_or_else(|| "OpenVPN GUI is not installed".to_string())?;
    let _ = openvpn_disconnect_all();
    let arg = profiles_map
        .get(profile)
        .and_then(|p| p.file_name())
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{profile}.ovpn"));
    let mut command = Command::new(exe);
    command.args(["--connect", &arg]);
    hide_window(&mut command);
    command.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

fn openvpn_disconnect_all() -> Result<(), String> {
    let gui = find_openvpn_gui().ok_or_else(|| "OpenVPN GUI is not installed".to_string())?;
    let output = run_process(&gui, &["--command", "disconnect_all"], 3)?;
    if output.status.success() {
        Ok(())
    } else {
        Err("OpenVPN disconnect failed".into())
    }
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
