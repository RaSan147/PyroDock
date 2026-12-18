use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use super::vpn_client::{ClientView, ProfileView, VpnClient};
use super::vpn_process::{hide_window, output_error, run_process};

pub struct OpenVpn {
    profiles: HashMap<String, PathBuf>,
}

impl OpenVpn {
    pub fn new() -> Self {
        let mut client = Self {
            profiles: HashMap::new(),
        };
        client.refresh();
        client
    }

    fn gui() -> Option<PathBuf> {
        [
            r"C:\Program Files\OpenVPN\bin\openvpn-gui.exe",
            r"C:\Program Files (x86)\OpenVPN\bin\openvpn-gui.exe",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
    }

    fn running() -> bool {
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

    fn discover() -> HashMap<String, PathBuf> {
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
        let mut seen: Vec<String> = profiles.values().map(|path| stem(path)).collect();
        for folder in candidates {
            collect_ovpn_files(&folder, &mut profiles, &mut seen);
        }
        profiles
    }
}

impl VpnClient for OpenVpn {
    fn id(&self) -> &'static str {
        "openvpn"
    }

    fn poll(&mut self) -> ClientView {
        let installed = Self::gui().is_some();
        let running = Self::running();
        let active = if running {
            active_profile(&self.profiles)
        } else {
            String::new()
        };
        let mut names: Vec<String> = self.profiles.keys().cloned().collect();
        names.sort_by_key(|name| name.to_lowercase());
        ClientView {
            id: self.id().into(),
            product: "OpenVPN".into(),
            installed,
            state: if running {
                "Connected".into()
            } else {
                "Disconnected".into()
            },
            title: if active.is_empty() {
                "OpenVPN".into()
            } else {
                active.clone()
            },
            header: "OVPN".into(),
            active_profile: active,
            profiles: names
                .into_iter()
                .map(|name| ProfileView {
                    label: format!("OVPN: {name}"),
                    id: name,
                })
                .collect(),
            menu: Vec::new(),
            controls: Vec::new(),
            dropdowns: Vec::new(),
            message: None,
        }
    }

    fn connect(&mut self, profile: &str) -> Result<(), String> {
        let exe = Self::gui().ok_or_else(|| "OpenVPN GUI is not installed".to_string())?;
        let arg = self
            .profiles
            .get(profile)
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{profile}.ovpn"));
        let mut command = Command::new(exe);
        command.args(["--connect", &arg]);
        hide_window(&mut command);
        command.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn disconnect(&mut self) -> Result<(), String> {
        let gui = Self::gui().ok_or_else(|| "OpenVPN GUI is not installed".to_string())?;
        let output = run_process(&gui, &["--command", "disconnect_all"], 3)?;
        output_error(&output, "OpenVPN disconnect failed")
    }

    fn refresh(&mut self) {
        self.profiles = Self::discover();
    }
}

fn parse_json_object(value: &Value) -> Option<Value> {
    match value {
        Value::Object(_) => Some(value.clone()),
        Value::String(text) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(|value| value.is_object()),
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
    let Ok(root) = std::fs::read_to_string(&cfg_path).and_then(|text| {
        serde_json::from_str::<Value>(&text).map_err(|e| std::io::Error::other(e.to_string()))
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
                .filter(|name| !name.trim().is_empty())
                .or_else(|| {
                    entry
                        .get("profileName")
                        .and_then(Value::as_str)
                        .filter(|name| !name.trim().is_empty())
                })
                .unwrap_or(uid);
            result.insert(display.trim().to_string(), ovpn_path);
        }
    }
    result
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
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("ovpn") {
            let name = stem(&path);
            if !profiles.contains_key(&name) && !seen.iter().any(|seen| seen.eq_ignore_ascii_case(&name))
            {
                profiles.insert(name.clone(), path);
                seen.push(name);
            }
        }
    }
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string()
}

fn log_is_connected(text: &str) -> bool {
    let lower = text.to_lowercase();
    let connected = lower.rfind("connected,success");
    let init = lower.rfind("initialization sequence completed");
    let exiting = lower.rfind("exiting");
    let auth_failed = lower.rfind("auth_failed");
    let fatal = lower.rfind("fatal error");
    let bad = [exiting, auth_failed, fatal].into_iter().flatten().max();
    let good = [connected, init].into_iter().flatten().max();
    match (good, bad) {
        (Some(good), Some(bad)) => good > bad,
        (Some(_), None) => true,
        _ => false,
    }
}

fn active_profile(profiles: &HashMap<String, PathBuf>) -> String {
    let Ok(home) = std::env::var("USERPROFILE") else {
        return String::new();
    };
    let log_dir = PathBuf::from(home).join("OpenVPN").join("log");
    let Ok(entries) = std::fs::read_dir(&log_dir) else {
        return String::new();
    };
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("log"))
        .filter_map(|path| {
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((modified, path))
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
    for (display, path) in profiles {
        if stem(path).eq_ignore_ascii_case(&config_name) {
            return display.clone();
        }
    }
    config_name
}
