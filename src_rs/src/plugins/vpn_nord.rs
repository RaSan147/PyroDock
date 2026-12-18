use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::Value;

use crate::plugin::MenuEntry;

use super::vpn_client::{ClientView, ControlView, ProfileView, VpnClient};
use super::vpn_process::{run_process, spawn_detached};

const COUNTRIES: &[&str] = &[
    "Albania",
    "Argentina",
    "Australia",
    "Austria",
    "Belgium",
    "Bosnia and Herzegovina",
    "Brazil",
    "Bulgaria",
    "Canada",
    "Chile",
    "Colombia",
    "Costa Rica",
    "Croatia",
    "Cyprus",
    "Czech Republic",
    "Denmark",
    "Estonia",
    "Finland",
    "France",
    "Georgia",
    "Germany",
    "Greece",
    "Hong Kong",
    "Hungary",
    "Iceland",
    "Indonesia",
    "Ireland",
    "Israel",
    "Italy",
    "Japan",
    "Latvia",
    "Lithuania",
    "Luxembourg",
    "Malaysia",
    "Mexico",
    "Moldova",
    "Netherlands",
    "New Zealand",
    "North Macedonia",
    "Norway",
    "Poland",
    "Portugal",
    "Romania",
    "Serbia",
    "Singapore",
    "Slovakia",
    "Slovenia",
    "South Africa",
    "South Korea",
    "Spain",
    "Sweden",
    "Switzerland",
    "Taiwan",
    "Thailand",
    "Turkey",
    "Ukraine",
    "United Arab Emirates",
    "United Kingdom",
    "United States",
    "Vietnam",
];

enum Update {
    Countries(Result<Vec<(String, u32)>, String>),
    Servers {
        country_id: u32,
        result: Result<Vec<String>, String>,
    },
}

pub struct Nord {
    country: String,
    country_id: u32,
    server: String,
    countries: Vec<(String, u32)>,
    servers: Vec<String>,
    message: Option<String>,
    tx: Sender<Update>,
    rx: Receiver<Update>,
}

impl Nord {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let fetch = tx.clone();
        std::thread::Builder::new()
            .name("nord-countries".into())
            .spawn(move || {
                let _ = fetch.send(Update::Countries(fetch_countries()));
            })
            .ok();
        Self {
            country: String::new(),
            country_id: 0,
            server: String::new(),
            countries: Vec::new(),
            servers: Vec::new(),
            message: None,
            tx,
            rx,
        }
    }

    fn exe() -> Option<PathBuf> {
        [
            r"C:\Program Files\NordVPN\NordVPN.exe",
            r"C:\Program Files (x86)\NordVPN\NordVPN.exe",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
    }

    fn installed() -> bool {
        Self::exe().is_some()
    }

    fn tunnel_state() -> String {
        if Self::exe().is_none() {
            return "not_installed".into();
        }
        match run_process(
            Path::new("netsh"),
            &["interface", "show", "interface", "name=NordLynx"],
            4,
        ) {
            Ok(output) => {
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                )
                .to_lowercase();
                let Some(rest) = text.split("connect state:").nth(1) else {
                    return "Disconnected".into();
                };
                let state = rest.lines().next().unwrap_or("").trim();
                if state == "connected" {
                    "Connected".into()
                } else {
                    "Disconnected".into()
                }
            }
            Err(_) => "error".into(),
        }
    }

    fn launch(args: &[&str]) -> Result<(), String> {
        let exe = Self::exe().ok_or_else(|| "NordVPN is not installed".to_string())?;
        spawn_detached(&exe, args)
    }

    fn drain(&mut self) {
        while let Ok(update) = self.rx.try_recv() {
            match update {
                Update::Countries(Ok(rows)) => self.countries = rows,
                Update::Countries(Err(error)) => {
                    self.message = Some(format!("NordVPN country list failed: {error}"));
                }
                Update::Servers {
                    country_id,
                    result: Ok(names),
                } => {
                    if self.country_id == country_id {
                        self.servers = names;
                    }
                }
                Update::Servers {
                    result: Err(error), ..
                } => {
                    self.message = Some(format!("NordVPN server list failed: {error}"));
                }
            }
        }
    }

    fn load_servers(&self, country_id: u32) {
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("nord-servers".into())
            .spawn(move || {
                let _ = tx.send(Update::Servers {
                    country_id,
                    result: fetch_servers(country_id),
                });
            })
            .ok();
    }
}

impl VpnClient for Nord {
    fn id(&self) -> &'static str {
        "nord"
    }

    fn poll(&mut self) -> ClientView {
        self.drain();
        let installed = Self::installed();
        let state = Self::tunnel_state();
        let connected = state == "Connected";
        let country_label = if self.country.is_empty() {
            "Recommended".to_string()
        } else {
            self.country.clone()
        };
        let server_label = if self.server.is_empty() {
            "Any server".to_string()
        } else {
            self.server.clone()
        };
        let countries = if self.countries.is_empty() {
            COUNTRIES
                .iter()
                .map(|name| ((*name).to_string(), 0u32))
                .collect()
        } else {
            self.countries.clone()
        };
        let mut country_menu = vec![MenuEntry::new("Recommended", "nord:country")];
        country_menu.extend(countries.into_iter().map(|(name, id)| {
            MenuEntry::new(name.clone(), format!("nord:country:{id}|{name}"))
        }));
        let mut server_menu = vec![MenuEntry::new("Any server", "nord:server")];
        server_menu.extend(
            self.servers
                .iter()
                .map(|name| MenuEntry::new(name.clone(), format!("nord:server:{name}"))),
        );
        ClientView {
            id: self.id().into(),
            product: "NordVPN".into(),
            installed,
            state,
            title: "NordVPN".into(),
            header: "NORD".into(),
            active_profile: if connected {
                "nord".into()
            } else {
                String::new()
            },
            profiles: if installed {
                vec![ProfileView {
                    id: "nord".into(),
                    label: "NordVPN".into(),
                }]
            } else {
                Vec::new()
            },
            menu: if installed || connected {
                vec![if connected {
                    MenuEntry::new("NordVPN disconnect", "disconnect:nord")
                } else {
                    MenuEntry::new("NordVPN connect", "connect:nord")
                }]
            } else {
                Vec::new()
            },
            controls: if installed {
                vec![
                    ControlView {
                        key: "nord:country",
                        label: country_label,
                    },
                    ControlView {
                        key: "nord:server",
                        label: server_label,
                    },
                ]
            } else {
                Vec::new()
            },
            dropdowns: if installed {
                vec![
                    ("nord:country".into(), country_menu),
                    ("nord:server".into(), server_menu),
                ]
            } else {
                Vec::new()
            },
            message: self.message.take(),
        }
    }

    fn connect(&mut self, _profile: &str) -> Result<(), String> {
        let server = self.server.trim();
        let country = self.country.trim();
        if !server.is_empty() && !server.eq_ignore_ascii_case("any server") {
            Self::launch(&["-c", "-n", server])
        } else if country.is_empty() || country.eq_ignore_ascii_case("recommended") {
            Self::launch(&["-c"])
        } else {
            Self::launch(&["-c", "-g", country])
        }
    }

    fn disconnect(&mut self) -> Result<(), String> {
        Self::launch(&["-d"])
    }

    fn apply(&mut self, action: &str) -> Result<bool, String> {
        if action == "nord:country" {
            self.country.clear();
            self.country_id = 0;
            self.server.clear();
            self.servers.clear();
            return Ok(true);
        }
        if action == "nord:server" {
            self.server.clear();
            return Ok(true);
        }
        if let Some(rest) = action.strip_prefix("nord:country:") {
            let (id, name) = rest.split_once('|').unwrap_or(("0", rest));
            let id = id.parse::<u32>().unwrap_or(0);
            self.country = name.to_string();
            self.country_id = id;
            self.server.clear();
            self.servers.clear();
            if id != 0 {
                self.load_servers(id);
            }
            return Ok(true);
        }
        if let Some(name) = action.strip_prefix("nord:server:") {
            self.server = name.to_string();
            return Ok(true);
        }
        Ok(false)
    }
}

fn fetch_countries() -> Result<Vec<(String, u32)>, String> {
    let body = reqwest::blocking::get("https://api.nordvpn.com/v1/servers/countries")
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            if item.get("serverCount").and_then(Value::as_u64).unwrap_or(0) == 0 {
                continue;
            }
            let Some(id) = item.get("id").and_then(Value::as_u64) else {
                continue;
            };
            rows.push((name.to_string(), id as u32));
        }
    }
    rows.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    if rows.is_empty() {
        return Err("country list was empty".into());
    }
    Ok(rows)
}

fn fetch_servers(country_id: u32) -> Result<Vec<String>, String> {
    let url =
        format!("https://api.nordvpn.com/v1/servers?filters[country_id]={country_id}&limit=5000");
    let body = reqwest::blocking::get(url)
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;
    let value: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(name) = item.get("name").and_then(Value::as_str) {
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    Ok(names)
}
