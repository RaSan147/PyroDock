use std::path::{Path, PathBuf};

use serde_json::Value;

use super::vpn_client::{ClientView, ProfileView, VpnClient};
use super::vpn_process::{output_error, run_process};

pub struct Warp;

impl Warp {
    pub fn new() -> Self {
        Self
    }

    fn cli() -> Option<PathBuf> {
        [
            r"C:\Program Files\Cloudflare\Cloudflare WARP\warp-cli.exe",
            r"C:\Program Files (x86)\Cloudflare\Cloudflare WARP\warp-cli.exe",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
    }

    fn run(action: &str) -> Result<(), String> {
        let cli = Self::cli().ok_or_else(|| "Cloudflare WARP CLI is not installed".to_string())?;
        let output = run_process(&cli, &[action], 10)?;
        output_error(&output, &format!("warp-cli {action} failed"))
    }

    fn status() -> String {
        let Some(cli) = Self::cli() else {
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
                        if let Some(Value::String(state)) = status {
                            if !state.is_empty() {
                                return state.clone();
                            }
                        }
                    }
                }
            }
        }
        match run_process(Path::new(&cli), &["status"], 4) {
            Ok(output) => parse_text_status(&output),
            Err(_) => "error".into(),
        }
    }
}

fn parse_text_status(output: &std::process::Output) -> String {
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

impl VpnClient for Warp {
    fn id(&self) -> &'static str {
        "warp"
    }

    fn poll(&mut self) -> ClientView {
        let installed = Self::cli().is_some();
        let state = Self::status();
        let connected = state == "Connected";
        ClientView {
            id: self.id().into(),
            product: "WARP".into(),
            installed,
            state: state.clone(),
            title: "WARP".into(),
            header: "WARP".into(),
            active_profile: if connected {
                "warp".into()
            } else {
                String::new()
            },
            profiles: vec![ProfileView {
                id: "warp".into(),
                label: "Cloudflare WARP".into(),
            }],
            menu: vec![if connected {
                crate::plugin::MenuEntry::new("WARP disconnect", "disconnect:warp")
            } else {
                crate::plugin::MenuEntry::new("WARP connect", "connect:warp")
            }],
            controls: Vec::new(),
            dropdowns: Vec::new(),
            message: None,
        }
    }

    fn connect(&mut self, _profile: &str) -> Result<(), String> {
        Self::run("connect")
    }

    fn disconnect(&mut self) -> Result<(), String> {
        Self::run("disconnect")
    }
}
