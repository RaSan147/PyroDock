use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context, FocusHandle, KeyDownEvent};
use obws::requests::inputs::InputId;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::plugin::{ActionSpec, Header, MenuEntry, PillControl, Plugin, SettingField, Status};
use crate::theme::color;
use crate::widgets;
use crate::window::DockView;

#[derive(Clone, Default)]
struct ObsState {
    connected: bool,
    recording: bool,
    paused: bool,
    streaming: bool,
    scene: String,
    error: String,
    mic: Option<AudioInputState>,
    desktop: Option<AudioInputState>,
}

#[derive(Clone, Default)]
struct AudioInputState {
    muted: bool,
}

#[derive(Copy, Clone)]
enum ObsCommand {
    Poll,
    Connect,
    ToggleRecord,
    TogglePause,
    ToggleStream,
    ToggleMic,
    ToggleDesktop,
    OpenFolder,
}

#[derive(Clone)]
struct ObsSettings {
    url: String,
    host: String,
    port: u16,
    password: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObsField {
    Url,
    Key,
}

pub struct ObsPlugin {
    config: Rc<std::cell::RefCell<Config>>,
    state: Arc<Mutex<ObsState>>,
    notice: Arc<Mutex<Option<(String, Instant)>>>,
    settings: Arc<Mutex<ObsSettings>>,
    /// Password discovered from OBS's local config when our saved key was stale.
    auto_key: Arc<Mutex<Option<String>>>,
    tx: UnboundedSender<ObsCommand>,
    url_input: widgets::TextInput,
    key_input: widgets::TextInput,
    active_field: ObsField,
}

impl ObsPlugin {
    pub fn new(
        config: Rc<std::cell::RefCell<Config>>,
        runtime: &tokio::runtime::Handle,
        url_focus: FocusHandle,
        key_focus: FocusHandle,
    ) -> Self {
        let settings = {
            let config = config.borrow();
            ObsSettings::from_config(&config)
        };
        let url_input =
            widgets::TextInput::new(url_focus, "ws://127.0.0.1:4455", widgets::InputMode::Text)
                .with_text(settings.url.clone());
        let key_input =
            widgets::TextInput::new(key_focus, "WebSocket key", widgets::InputMode::Text)
                .with_text(settings.password.clone());
        let settings = Arc::new(Mutex::new(settings));
        let state = Arc::new(Mutex::new(ObsState::default()));
        let notice = Arc::new(Mutex::new(None));
        let auto_key = Arc::new(Mutex::new(None));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ObsCommand>();

        let worker_state = Arc::clone(&state);
        let worker_notice = Arc::clone(&notice);
        let worker_settings = Arc::clone(&settings);
        let worker_auto_key = Arc::clone(&auto_key);
        runtime.spawn(async move {
            let mut client: Option<obws::Client> = None;
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        refresh(
                            &mut client,
                            &worker_settings,
                            &worker_auto_key,
                            &worker_state,
                            &worker_notice,
                        )
                        .await;
                    }
                    command = rx.recv() => {
                        let Some(command) = command else { break; };
                        if matches!(command, ObsCommand::Connect) {
                            client = None;
                            refresh(
                                &mut client,
                                &worker_settings,
                                &worker_auto_key,
                                &worker_state,
                                &worker_notice,
                            )
                            .await;
                            continue;
                        }
                        if matches!(command, ObsCommand::Poll) {
                            refresh(
                                &mut client,
                                &worker_settings,
                                &worker_auto_key,
                                &worker_state,
                                &worker_notice,
                            )
                            .await;
                            continue;
                        }
                        if client.is_none() {
                            match connect_settings(&worker_settings, &worker_auto_key).await {
                                Ok(c) => client = Some(c),
                                Err(error) => {
                                    if is_connection_refused(&error) {
                                        clear_notice(&worker_notice);
                                        publish(&worker_state, false, false, false, false, "", "");
                                    } else {
                                        set_notice(&worker_notice, format!("OBS connection failed: {error}"));
                                        publish(&worker_state, false, false, false, false, "", &error);
                                    }
                                    continue;
                                }
                            }
                        }
                        let Some(c) = client.as_ref() else { continue; };
                        match command {
                            ObsCommand::OpenFolder => {
                                match open_record_folder(c).await {
                                    Ok(message) => set_notice(&worker_notice, message),
                                    Err(error) => {
                                        set_notice(&worker_notice, format!("Open folder failed: {error}"));
                                    }
                                }
                                continue;
                            }
                            ObsCommand::ToggleMic | ObsCommand::ToggleDesktop => {
                                let desktop = matches!(command, ObsCommand::ToggleDesktop);
                                match toggle_audio(c, desktop).await {
                                    Ok(message) => set_notice(&worker_notice, message),
                                    Err(error) => {
                                        set_notice(&worker_notice, format!("Audio toggle failed: {error}"));
                                    }
                                }
                                refresh(
                                    &mut client,
                                    &worker_settings,
                                    &worker_auto_key,
                                    &worker_state,
                                    &worker_notice,
                                )
                                .await;
                                continue;
                            }
                            _ => {}
                        }
                        let (label, result) = match command {
                            ObsCommand::ToggleRecord => ("Record", toggle_record(c).await),
                            ObsCommand::TogglePause => ("Record pause", toggle_pause(c).await),
                            ObsCommand::ToggleStream => ("Stream", toggle_stream(c).await),
                            ObsCommand::Poll
                            | ObsCommand::Connect
                            | ObsCommand::ToggleMic
                            | ObsCommand::ToggleDesktop
                            | ObsCommand::OpenFolder => unreachable!(),
                        };
                        match result {
                            Ok(()) => set_notice(&worker_notice, format!("{label} command sent")),
                            Err(error) => {
                                client = None;
                                if is_connection_refused(&error) {
                                    clear_notice(&worker_notice);
                                } else {
                                    set_notice(&worker_notice, format!("{label} failed: {error}"));
                                }
                            }
                        }
                        refresh(
                            &mut client,
                            &worker_settings,
                            &worker_auto_key,
                            &worker_state,
                            &worker_notice,
                        )
                        .await;
                    }
                }
            }
        });

        // Kick an immediate poll.
        let _ = tx.send(ObsCommand::Poll);
        Self {
            config,
            state,
            notice,
            settings,
            auto_key,
            tx,
            url_input,
            key_input,
            active_field: ObsField::Url,
        }
    }

    fn notice_text(&self) -> Option<String> {
        let notice = self.notice.lock().ok()?;
        let (text, at) = notice.as_ref()?;
        if at.elapsed() > Duration::from_secs(7) {
            None
        } else {
            Some(text.clone())
        }
    }

    /// Apply the current field values. With `connect_now` the worker drops its
    /// current client and reconnects immediately; otherwise the next retry tick
    /// picks the new settings up.
    fn apply_drafts(&mut self, connect_now: bool) {
        let url = self.url_input.text().trim().to_string();
        let key = self.key_input.text().to_string();
        let (host, port) = match ObsSettings::parse_url(&url) {
            Ok(parsed) => parsed,
            Err(error) => {
                if connect_now {
                    set_notice(&self.notice, format!("OBS settings: {error}"));
                }
                return;
            }
        };
        {
            let Ok(mut settings) = self.settings.lock() else {
                return;
            };
            settings.url = url.clone();
            settings.host = host.clone();
            settings.port = port;
            settings.password = key.clone();
        }
        {
            let mut config = self.config.borrow_mut();
            config.set_scoped("obs", "url", Value::String(url));
            config.set_scoped("obs", "host", Value::String(host));
            config.set_scoped("obs", "port", Value::from(port));
            config.set_scoped("obs", "password", Value::String(key));
            let _ = config.save();
        }
        if connect_now {
            let _ = self.tx.send(ObsCommand::Connect);
            set_notice(&self.notice, "Connecting...".into());
        }
    }

    fn apply_and_connect(&mut self) {
        self.apply_drafts(true);
    }
}

impl Plugin for ObsPlugin {
    fn id(&self) -> &'static str {
        "obs"
    }
    fn name(&self) -> &'static str {
        "OBS"
    }
    fn icon(&self) -> &'static str {
        "broadcast"
    }
    fn priority(&self) -> i32 {
        20
    }

    fn header(&self) -> Header {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        if !state.connected {
            return Header {
                label: "OBS off".into(),
                status: Some(Status::Muted),
                ..Default::default()
            };
        }
        let (label, status) = if state.recording && state.streaming {
            ("LIVE", Status::Danger)
        } else if state.recording {
            ("REC", Status::Danger)
        } else if state.streaming {
            ("LIVE", Status::Danger)
        } else {
            ("OBS", Status::Success)
        };
        let mut controls = Vec::new();
        if let Some(mic) = &state.mic {
            controls.push(PillControl {
                action: "toggle_mic",
                icon: if mic.muted { "mic-off" } else { "mic" },
                tooltip: if mic.muted { "Unmute mic" } else { "Mute mic" }.into(),
                color: if mic.muted {
                    color::DANGER()
                } else {
                    color::TEXT_SECONDARY()
                },
            });
        }
        controls.push(PillControl {
            action: "toggle_record",
            icon: if state.recording { "stop" } else { "record" },
            tooltip: if state.recording {
                "Stop recording"
            } else {
                "Start recording"
            }
            .into(),
            color: if state.recording {
                color::TEXT_PRIMARY()
            } else {
                color::DANGER()
            },
        });
        Header {
            label: label.into(),
            status: Some(status),
            controls,
            ..Default::default()
        }
    }

    fn tile_title(&self) -> String {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        if state.connected {
            "OBS connected".into()
        } else {
            "OBS offline".into()
        }
    }

    fn tile_subtitle(&self) -> String {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        let mut subtitle = if !state.connected {
            let error = state.error.trim();
            let lower = error.to_lowercase();
            if error.is_empty()
                || lower.contains("1225")
                || lower.contains("refused")
                || lower.contains("tcp connect")
            {
                "OBS not running · WebSocket :4455".to_string()
            } else if lower.contains("authentication") || lower.contains("password") {
                "Authentication failed · check WebSocket key".to_string()
            } else if lower.contains("version") {
                format!("OBS version unsupported · {error}")
            } else {
                format!("Connection failed · {error}")
            }
        } else {
            let mut bits = Vec::new();
            if state.recording {
                bits.push(if state.paused { "REC (PAUSED)" } else { "REC" });
            }
            if state.streaming {
                bits.push("LIVE");
            }
            if !state.scene.is_empty() {
                bits.push(state.scene.as_str());
            }
            if bits.is_empty() {
                "Idle".to_string()
            } else {
                bits.join("  ·  ")
            }
        };
        if let Some(notice) = self.notice_text() {
            subtitle = format!("{subtitle}  ·  {notice}");
        }
        subtitle
    }

    fn tile_status(&self) -> Status {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        if !state.connected {
            Status::Muted
        } else if state.recording || state.streaming {
            Status::Danger
        } else {
            Status::Success
        }
    }

    fn actions(&self) -> Vec<ActionSpec> {
        vec![
            ActionSpec::enabled("reconnect", "refresh", "Reconnect"),
            ActionSpec::enabled("launch", "power", "Launch OBS"),
        ]
    }

    fn primary(&mut self, _cx: &mut Context<DockView>) {
        let _ = self.tx.send(ObsCommand::ToggleRecord);
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        match action {
            "edit_url" => {
                self.active_field = ObsField::Url;
            }
            "edit_key" => {
                self.active_field = ObsField::Key;
            }
            "connect" => {
                self.apply_and_connect();
            }
            "toggle_record" => {
                let _ = self.tx.send(ObsCommand::ToggleRecord);
            }
            "toggle_pause" => {
                let _ = self.tx.send(ObsCommand::TogglePause);
            }
            "toggle_stream" => {
                let _ = self.tx.send(ObsCommand::ToggleStream);
            }
            "toggle_mic" => {
                let _ = self.tx.send(ObsCommand::ToggleMic);
            }
            "toggle_desktop" => {
                let _ = self.tx.send(ObsCommand::ToggleDesktop);
            }
            "open_folder" => {
                let _ = self.tx.send(ObsCommand::OpenFolder);
            }
            "reconnect" => {
                let _ = self.tx.send(ObsCommand::Poll);
            }
            "launch" => {
                let (ok, message) = launch_obs();
                if let Ok(mut notice) = self.notice.lock() {
                    *notice = Some((message, Instant::now()));
                }
                let _ = ok;
            }
            _ => {}
        }
    }

    fn text_input(&mut self, event: &KeyDownEvent, cx: &mut Context<DockView>) {
        let outcome = match self.active_field {
            ObsField::Url => self.url_input.handle_key(event, cx),
            ObsField::Key => self.key_input.handle_key(event, cx),
        };
        if outcome.submitted {
            self.apply_and_connect();
        } else if outcome.changed {
            // Apply live so a typed/pasted key or URL is used on the next retry
            // even if the user never presses Enter or clicks Connect.
            self.apply_drafts(false);
        } else if outcome.cancelled {
            let snapshot = self
                .settings
                .lock()
                .ok()
                .map(|settings| (settings.url.clone(), settings.password.clone()));
            if let Some((url, key)) = snapshot {
                self.url_input.set_text(url);
                self.key_input.set_text(key);
            }
        }
    }

    fn tick(&mut self, _cx: &mut Context<DockView>) {
        let resolved = self.auto_key.lock().ok().and_then(|mut slot| slot.take());
        if let Some(password) = resolved {
            if self.key_input.text() != password {
                self.key_input.set_text(password.clone());
                self.config
                    .borrow_mut()
                    .set_scoped("obs", "password", Value::String(password));
            }
        }
    }

    fn menu(&self) -> Vec<MenuEntry> {
        let connected = self.state.lock().map(|s| s.connected).unwrap_or(false);
        let mut items = Vec::new();
        if !connected {
            items.push(MenuEntry::new("Launch OBS", "launch"));
        }
        items.push(MenuEntry::new("Reconnect", "reconnect"));
        items.push(MenuEntry::new("Mute/Unmute microphone", "toggle_mic"));
        items.push(MenuEntry::new(
            "Mute/Unmute desktop audio",
            "toggle_desktop",
        ));
        items.push(MenuEntry::new("Open recordings folder", "open_folder"));
        items
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        let record_label = if state.recording {
            "Stop Rec"
        } else {
            "Start Rec"
        };
        let pause_label = if state.paused { "Resume" } else { "Pause" };
        let stream_label = if state.streaming {
            "Stop Stream"
        } else {
            "Start Stream"
        };
        let mic_label = match &state.mic {
            Some(mic) if mic.muted => "Unmute Mic",
            _ => "Mute Mic",
        };
        let desktop_label = match &state.desktop {
            Some(desktop) if desktop.muted => "Unmute Desktop",
            _ => "Mute Desktop",
        };
        let url_field = widgets::text_field(cx, "obs", "edit_url", "obs-url", &self.url_input)
            .flex_1()
            .min_w(gpui::px(0.));
        let key_field = widgets::text_field(cx, "obs", "edit_key", "obs-key", &self.key_input)
            .w(gpui::px(130.));
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(4.))
            .pt(gpui::px(2.))
            .child(
                gpui::div()
                    .flex()
                    .gap(gpui::px(6.))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "toggle_record",
                        record_label,
                        state.connected,
                    ))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "toggle_pause",
                        pause_label,
                        state.connected && state.recording,
                    ))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "toggle_stream",
                        stream_label,
                        state.connected,
                    )),
            )
            .child(
                gpui::div()
                    .flex()
                    .gap(gpui::px(6.))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "toggle_mic",
                        mic_label,
                        state.connected && state.mic.is_some(),
                    ))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "toggle_desktop",
                        desktop_label,
                        state.connected && state.desktop.is_some(),
                    ))
                    .child(widgets::text_button(
                        cx,
                        "obs",
                        "open_folder",
                        "Save Folder",
                        state.connected,
                    )),
            )
            .child(
                gpui::div()
                    .flex()
                    .items_center()
                    .gap(gpui::px(4.))
                    .child(url_field)
                    .child(key_field)
                    .child(widgets::text_button(cx, "obs", "connect", "Connect", true)),
            )
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        94.0
    }

    fn settings_fields(&self) -> Vec<SettingField> {
        vec![
            SettingField::text(
                "host",
                "Host",
                "127.0.0.1",
                "127.0.0.1",
            ),
            SettingField::int(
                "port",
                "Port",
                1,
                65535,
                1,
                4455,
            ),
            SettingField::text(
                "password",
                "Password",
                "",
                "",
            ),
        ]
    }

    fn apply_settings(&mut self, values: &[(&str, Value)], _cx: &mut Context<DockView>) {
        let mut host = "127.0.0.1".to_string();
        let mut port: u16 = 4455;
        let mut password = String::new();
        let mut changed = false;
        for (key, value) in values {
            match *key {
                "host" => {
                    if let Value::String(v) = value {
                        host = v.clone();
                        self.config
                            .borrow_mut()
                            .set_scoped("obs", "host", Value::String(v.clone()));
                        changed = true;
                    }
                }
                "port" => {
                    if let Value::Number(n) = value {
                        port = n.as_u64().unwrap_or(4455) as u16;
                        self.config
                            .borrow_mut()
                            .set_scoped("obs", "port", Value::from(port as i64));
                        changed = true;
                    }
                }
                "password" => {
                    if let Value::String(v) = value {
                        password = v.clone();
                        self.config
                            .borrow_mut()
                            .set_scoped("obs", "password", Value::String(v.clone()));
                        changed = true;
                    }
                }
                _ => {}
            }
        }
        if changed {
            let mut settings = self.settings.lock().unwrap();
            settings.host = host.clone();
            settings.port = port;
            settings.password = password;
            // Rebuild URL
            settings.url = format!("ws://{host}:{port}");
        }
    }
}

fn set_notice(notice: &Arc<Mutex<Option<(String, Instant)>>>, text: String) {
    if let Ok(mut notice) = notice.lock() {
        *notice = Some((text, Instant::now()));
    }
}

fn clear_notice(notice: &Arc<Mutex<Option<(String, Instant)>>>) {
    if let Ok(mut notice) = notice.lock() {
        *notice = None;
    }
}

fn is_connection_refused(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("connection refused")
        || error.contains("actively refused")
        || error.contains("os error 10061")
}

fn publish(
    state: &Arc<Mutex<ObsState>>,
    connected: bool,
    recording: bool,
    paused: bool,
    streaming: bool,
    scene: &str,
    error: &str,
) {
    if let Ok(mut state) = state.lock() {
        state.connected = connected;
        state.recording = connected && recording;
        state.paused = connected && paused;
        state.streaming = connected && streaming;
        state.scene = scene.to_string();
        state.error = error.to_string();
        if !connected {
            state.mic = None;
            state.desktop = None;
        }
    }
}

impl ObsSettings {
    fn from_config(config: &Config) -> Self {
        let url = Self::stored_url(config);
        let password = config
            .get_scoped("obs", "password")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let (host, port) = Self::parse_url(&url).unwrap_or_else(|_| ("127.0.0.1".into(), 4455));
        Self {
            url,
            host,
            port,
            password,
        }
    }

    fn stored_url(config: &Config) -> String {
        if let Some(url) = config
            .get_scoped("obs", "url")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            return url.to_string();
        }
        let host = config
            .get_scoped("obs", "host")
            .and_then(|v| v.as_str())
            .unwrap_or("127.0.0.1");
        let port = config
            .get_scoped("obs", "port")
            .and_then(|v| v.as_u64())
            .unwrap_or(4455) as u16;
        if host.contains("://") {
            host.to_string()
        } else {
            format!("ws://{host}:{port}")
        }
    }

    fn parse_url(input: &str) -> Result<(String, u16), String> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err("WebSocket URL is empty".into());
        }
        let rest = if let Some(rest) = trimmed.strip_prefix("ws://") {
            rest
        } else if trimmed.starts_with("wss://") {
            return Err("wss:// is not supported; use ws://".into());
        } else if trimmed.contains("://") {
            return Err("use a ws:// URL such as ws://127.0.0.1:4455".into());
        } else {
            trimmed
        };
        let authority = rest.split('/').next().unwrap_or("").trim();
        if authority.is_empty() {
            return Err("missing host".into());
        }
        let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
            let Some(end) = stripped.find(']') else {
                return Err("invalid IPv6 host".into());
            };
            let host = &stripped[..end];
            let after = &stripped[end + 1..];
            let port = if let Some(port) = after.strip_prefix(':') {
                port.parse::<u16>()
                    .map_err(|_| "invalid port".to_string())?
            } else {
                4455
            };
            (host, port)
        } else if let Some((host, port)) = authority.rsplit_once(':') {
            let port = port
                .parse::<u16>()
                .map_err(|_| "invalid port".to_string())?;
            (host, port)
        } else {
            (authority, 4455)
        };
        if host.is_empty() {
            return Err("missing host".into());
        }
        Ok((host.to_string(), port))
    }

    async fn connect(&self) -> Result<obws::Client, String> {
        let config = obws::client::ConnectConfig {
            host: self.host.as_str(),
            port: self.port,
            dangerous: None,
            password: if self.password.is_empty() {
                None
            } else {
                Some(self.password.as_str())
            },
            event_subscriptions: Some(obws::requests::EventSubscription::NONE),
            broadcast_capacity: obws::client::DEFAULT_BROADCAST_CAPACITY,
            connect_timeout: Duration::from_secs(3),
        };
        obws::Client::connect_with_config(config)
            .await
            .map_err(|error| {
                let mut text = error.to_string();
                let mut source = std::error::Error::source(&error);
                while let Some(cause) = source {
                    text.push_str(": ");
                    text.push_str(&cause.to_string());
                    source = cause.source();
                }
                text
            })
    }
}

fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "::1"
        || host == "[::1]"
}

/// Read the WebSocket password OBS itself has saved on this machine.
fn local_obs_password() -> Option<String> {
    let appdata = std::env::var_os("APPDATA")?;
    let path = PathBuf::from(appdata)
        .join("obs-studio")
        .join("plugin_config")
        .join("obs-websocket")
        .join("config.json");
    let text = std::fs::read_to_string(path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    if !value
        .get("server_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        return None;
    }
    let password = value.get("server_password")?.as_str()?.to_string();
    if password.is_empty() {
        None
    } else {
        Some(password)
    }
}

async fn connect_settings(
    settings: &Arc<Mutex<ObsSettings>>,
    auto_key: &Arc<Mutex<Option<String>>>,
) -> Result<obws::Client, String> {
    let snapshot = settings
        .lock()
        .map_err(|_| "OBS settings unavailable".to_string())?
        .clone();
    match snapshot.connect().await {
        Ok(client) => Ok(client),
        Err(error) => {
            if !is_local_host(&snapshot.host) {
                return Err(error);
            }
            let Some(password) = local_obs_password() else {
                return Err(error);
            };
            if password == snapshot.password {
                return Err(error);
            }
            let mut retry = snapshot;
            retry.password = password.clone();
            match retry.connect().await {
                Ok(client) => {
                    if let Ok(mut current) = settings.lock() {
                        *current = retry;
                    }
                    if let Ok(mut slot) = auto_key.lock() {
                        *slot = Some(password);
                    }
                    Ok(client)
                }
                Err(_) => Err(error),
            }
        }
    }
}

async fn refresh(
    client: &mut Option<obws::Client>,
    settings: &Arc<Mutex<ObsSettings>>,
    auto_key: &Arc<Mutex<Option<String>>>,
    state: &Arc<Mutex<ObsState>>,
    notice: &Arc<Mutex<Option<(String, Instant)>>>,
) {
    if client.is_none() {
        match connect_settings(settings, auto_key).await {
            Ok(c) => *client = Some(c),
            Err(error) => {
                let connection_refused = is_connection_refused(&error);
                if connection_refused {
                    clear_notice(notice);
                } else {
                    tracing::warn!(%error, "OBS WebSocket connect failed");
                }
                let error = if connection_refused { "" } else { &error };
                publish(state, false, false, false, false, "", error);
                return;
            }
        }
    }
    let Some(c) = client.as_ref() else {
        return;
    };
    let record = c.recording().status().await;
    let stream = c.streaming().status().await;
    let scene = c.scenes().current_program_scene().await;
    match (record, stream, scene) {
        (Ok(rec), Ok(stream), Ok(scene)) => {
            publish(
                state,
                true,
                rec.active,
                rec.paused,
                stream.active,
                &scene.id.name,
                "",
            );
            refresh_audio(c, state).await;
        }
        (record, stream, scene) => {
            let error = record
                .err()
                .or_else(|| stream.err())
                .or_else(|| scene.err())
                .map(|e| e.to_string())
                .unwrap_or_default();
            *client = None;
            let connection_refused = is_connection_refused(&error);
            if connection_refused {
                clear_notice(notice);
            } else {
                tracing::warn!(%error, "OBS WebSocket request failed");
            }
            let error = if connection_refused { "" } else { &error };
            publish(state, false, false, false, false, "", error);
        }
    }
}

async fn audio_input_names(
    client: &obws::Client,
) -> Result<(Option<String>, Option<String>), String> {
    let specials = client
        .inputs()
        .specials()
        .await
        .map_err(|error| error.to_string())?;
    let mut mic = specials
        .mic1
        .or(specials.mic2)
        .or(specials.mic3)
        .or(specials.mic4);
    let mut desktop = specials.desktop1.or(specials.desktop2);
    if mic.is_none() || desktop.is_none() {
        if let Ok(inputs) = client.inputs().list(None).await {
            for input in inputs {
                let kind = input.unversioned_kind.to_lowercase();
                let name = input.id.name.clone();
                if name.is_empty() {
                    continue;
                }
                if mic.is_none() && kind.contains("input_capture") {
                    mic = Some(name);
                } else if desktop.is_none() && kind.contains("output_capture") {
                    desktop = Some(name);
                }
            }
        }
    }
    Ok((mic, desktop))
}

async fn refresh_audio(client: &obws::Client, state: &Arc<Mutex<ObsState>>) {
    let Ok((mic_name, desktop_name)) = audio_input_names(client).await else {
        return;
    };
    let mic = match mic_name {
        Some(name) => client
            .inputs()
            .muted(InputId::Name(&name))
            .await
            .ok()
            .map(|muted| AudioInputState { muted }),
        None => None,
    };
    let desktop = match desktop_name {
        Some(name) => client
            .inputs()
            .muted(InputId::Name(&name))
            .await
            .ok()
            .map(|muted| AudioInputState { muted }),
        None => None,
    };
    if let Ok(mut state) = state.lock() {
        state.mic = mic;
        state.desktop = desktop;
    }
}

async fn toggle_audio(client: &obws::Client, desktop: bool) -> Result<String, String> {
    let (mic, desktop_name) = audio_input_names(client).await?;
    let name = if desktop { desktop_name } else { mic };
    let name = name.ok_or_else(|| {
        if desktop {
            "no desktop audio input".to_string()
        } else {
            "no microphone input".to_string()
        }
    })?;
    let muted = client
        .inputs()
        .toggle_mute(InputId::Name(&name))
        .await
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "{} {}",
        if desktop {
            "Desktop audio"
        } else {
            "Microphone"
        },
        if muted { "muted" } else { "unmuted" }
    ))
}

async fn open_record_folder(client: &obws::Client) -> Result<String, String> {
    let directory = client
        .config()
        .record_directory()
        .await
        .map_err(|error| error.to_string())?;
    if directory.trim().is_empty() {
        return Err("recording folder is empty".to_string());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&directory)
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok(format!("Opened {directory}"))
    }
    #[cfg(not(windows))]
    {
        let _ = directory;
        Err("opening folders is only supported on Windows".to_string())
    }
}

async fn toggle_record(client: &obws::Client) -> Result<(), String> {
    let status = client
        .recording()
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if status.active {
        client.recording().stop().await.map_err(|e| e.to_string())?;
    } else {
        client
            .recording()
            .start()
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn toggle_pause(client: &obws::Client) -> Result<(), String> {
    client
        .recording()
        .toggle_pause()
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

async fn toggle_stream(client: &obws::Client) -> Result<(), String> {
    let status = client
        .streaming()
        .status()
        .await
        .map_err(|e| e.to_string())?;
    if status.active {
        client.streaming().stop().await.map_err(|e| e.to_string())?;
    } else {
        client
            .streaming()
            .start()
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn launch_obs() -> (bool, String) {
    let mut candidates = Vec::new();
    if let Ok(program_files) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(program_files).join("obs-studio/bin/64bit/obs64.exe"));
    }
    if let Ok(program_files_x86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(program_files_x86).join("obs-studio/bin/64bit/obs64.exe"));
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        candidates
            .push(PathBuf::from(local_app_data).join("Programs/obs-studio/bin/64bit/obs64.exe"));
    }
    for exe in candidates {
        if exe.is_file() {
            let mut command = Command::new(&exe);
            if let Some(parent) = exe.parent() {
                command.current_dir(parent);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }
            return match command.spawn() {
                Ok(_) => (true, "Launching OBS...".into()),
                Err(error) => (false, format!("Launch failed: {error}")),
            };
        }
    }
    (false, "obs64.exe not found".into())
}

#[cfg(test)]
mod tests {
    use super::is_connection_refused;

    #[test]
    fn recognizes_expected_connection_refusals() {
        assert!(is_connection_refused(
            "failed to connect: actively refused it (os error 10061)"
        ));
        assert!(is_connection_refused("Connection refused"));
        assert!(!is_connection_refused("authentication failed"));
        assert!(!is_connection_refused("unsupported OBS version"));
    }
}
