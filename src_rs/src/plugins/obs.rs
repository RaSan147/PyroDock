use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::plugin::{ActionSpec, Header, MenuEntry, Plugin, Status};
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
}

#[derive(Copy, Clone)]
enum ObsCommand {
    Poll,
    ToggleRecord,
    TogglePause,
    ToggleStream,
}

pub struct ObsPlugin {
    state: Arc<Mutex<ObsState>>,
    notice: Arc<Mutex<Option<(String, Instant)>>>,
    tx: UnboundedSender<ObsCommand>,
}

impl ObsPlugin {
    pub fn new(config: Rc<std::cell::RefCell<Config>>, runtime: &tokio::runtime::Handle) -> Self {
        let (host, port, password) = {
            let config = config.borrow();
            (
                config
                    .get_scoped("obs", "host")
                    .and_then(|v| v.as_str())
                    .unwrap_or("127.0.0.1")
                    .to_string(),
                config
                    .get_scoped("obs", "port")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(4455) as u16,
                config
                    .get_scoped("obs", "password")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            )
        };
        let state = Arc::new(Mutex::new(ObsState::default()));
        let notice = Arc::new(Mutex::new(None));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ObsCommand>();

        let worker_state = Arc::clone(&state);
        let worker_notice = Arc::clone(&notice);
        runtime.spawn(async move {
            let mut client: Option<obws::Client> = None;
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        refresh(&mut client, &host, port, &password, &worker_state).await;
                    }
                    command = rx.recv() => {
                        let Some(command) = command else { break; };
                        if matches!(command, ObsCommand::Poll) {
                            refresh(&mut client, &host, port, &password, &worker_state).await;
                            continue;
                        }
                        if client.is_none() {
                            match connect(&host, port, &password).await {
                                Ok(c) => client = Some(c),
                                Err(error) => {
                                    set_notice(&worker_notice, format!("OBS is not running ({error})"));
                                    publish(&worker_state, false, false, false, false, "", &error);
                                    continue;
                                }
                            }
                        }
                        let Some(c) = client.as_ref() else { continue; };
                        let (label, result) = match command {
                            ObsCommand::ToggleRecord => ("Record", toggle_record(c).await),
                            ObsCommand::TogglePause => ("Record pause", toggle_pause(c).await),
                            ObsCommand::ToggleStream => ("Stream", toggle_stream(c).await),
                            ObsCommand::Poll => unreachable!(),
                        };
                        match result {
                            Ok(()) => set_notice(&worker_notice, format!("{label} command sent")),
                            Err(error) => {
                                client = None;
                                set_notice(&worker_notice, format!("{label} failed: {error}"));
                            }
                        }
                        refresh(&mut client, &host, port, &password, &worker_state).await;
                    }
                }
            }
        });

        // Kick an immediate poll.
        let _ = tx.send(ObsCommand::Poll);
        Self { state, notice, tx }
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
        Header {
            label: label.into(),
            status: Some(status),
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
            let error = state.error.to_lowercase();
            if error.is_empty()
                || error.contains("1225")
                || error.contains("refused")
                || error.contains("connect")
            {
                "OBS not running · WebSocket :4455".to_string()
            } else if error.contains("auth") || error.contains("password") {
                "Authentication failed · edit config.json".to_string()
            } else {
                "Connection failed · Check OBS WebSocket".to_string()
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
            "toggle_record" => {
                let _ = self.tx.send(ObsCommand::ToggleRecord);
            }
            "toggle_pause" => {
                let _ = self.tx.send(ObsCommand::TogglePause);
            }
            "toggle_stream" => {
                let _ = self.tx.send(ObsCommand::ToggleStream);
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

    fn menu(&self) -> Vec<MenuEntry> {
        let connected = self.state.lock().map(|s| s.connected).unwrap_or(false);
        let mut items = Vec::new();
        if !connected {
            items.push(MenuEntry::new("Launch OBS", "launch"));
        }
        items.push(MenuEntry::new("Reconnect", "reconnect"));
        items
    }

    fn render_detail(&self, cx: &mut Context<DockView>) -> AnyElement {
        let state = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        let record_label = if state.recording { "Stop Rec" } else { "Start Rec" };
        let pause_label = if state.paused { "Resume" } else { "Pause" };
        let stream_label = if state.streaming {
            "Stop Stream"
        } else {
            "Start Stream"
        };
        gpui::div()
            .flex()
            .gap(gpui::px(6.))
            .pt(gpui::px(2.))
            .child(widgets::text_button(
                cx,
                "obs",
                "toggle_record",
                record_label,
                true,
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
                true,
            ))
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        34.0
    }
}

fn set_notice(notice: &Arc<Mutex<Option<(String, Instant)>>>, text: String) {
    if let Ok(mut notice) = notice.lock() {
        *notice = Some((text, Instant::now()));
    }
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
    }
}

async fn connect(host: &str, port: u16, password: &str) -> Result<obws::Client, String> {
    let config = obws::client::ConnectConfig {
        host,
        port,
        password: if password.is_empty() {
            None
        } else {
            Some(password)
        },
        event_subscriptions: Some(obws::requests::EventSubscription::NONE),
        broadcast_capacity: None,
        connect_timeout: Duration::from_secs(3),
    };
    obws::Client::connect_with_config(config)
        .await
        .map_err(|e| e.to_string())
}

async fn refresh(
    client: &mut Option<obws::Client>,
    host: &str,
    port: u16,
    password: &str,
    state: &Arc<Mutex<ObsState>>,
) {
    if client.is_none() {
        match connect(host, port, password).await {
            Ok(c) => *client = Some(c),
            Err(error) => {
                publish(state, false, false, false, false, "", &error);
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
        }
        (record, stream, scene) => {
            let error = record
                .err()
                .or_else(|| stream.err())
                .or_else(|| scene.err())
                .map(|e| e.to_string())
                .unwrap_or_default();
            *client = None;
            publish(state, false, false, false, false, "", &error);
        }
    }
}

async fn toggle_record(client: &obws::Client) -> Result<(), String> {
    let status = client.recording().status().await.map_err(|e| e.to_string())?;
    if status.active {
        client.recording().stop().await.map_err(|e| e.to_string())?;
    } else {
        client.recording().start().await.map_err(|e| e.to_string())?;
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
    let status = client.streaming().status().await.map_err(|e| e.to_string())?;
    if status.active {
        client.streaming().stop().await.map_err(|e| e.to_string())?;
    } else {
        client.streaming().start().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn launch_obs() -> (bool, String) {
    let mut candidates = Vec::new();
    if let Ok(program_files) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(program_files).join("obs-studio/bin/64bit/obs64.exe"));
    }
    if let Ok(program_files_x86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(
            PathBuf::from(program_files_x86).join("obs-studio/bin/64bit/obs64.exe"),
        );
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app_data).join("Programs/obs-studio/bin/64bit/obs64.exe"));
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
