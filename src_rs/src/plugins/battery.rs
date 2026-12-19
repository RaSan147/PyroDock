use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{AnyElement, Context, SharedString};
use serde::{Deserialize, Serialize};

use crate::battery_history::BatteryHistory;
use crate::hid_util::{enumerate_hid_devices, HidDeviceEntry, HidHandle, set_poll_stop};
use crate::plugin::{Header, Plugin, Status};
use crate::window::DockView;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    Mouse,
    Headset,
    Gamepad,
    Keyboard,
    Speaker,
    Phone,
    Bluetooth,
    Laptop,
    Ups,
    Unknown,
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceKind::Mouse => write!(f, "Mouse"),
            DeviceKind::Headset => write!(f, "Headset"),
            DeviceKind::Gamepad => write!(f, "Gamepad"),
            DeviceKind::Keyboard => write!(f, "Keyboard"),
            DeviceKind::Speaker => write!(f, "Speaker"),
            DeviceKind::Phone => write!(f, "Phone"),
            DeviceKind::Bluetooth => write!(f, "Bluetooth"),
            DeviceKind::Laptop => write!(f, "Laptop"),
            DeviceKind::Ups => write!(f, "Ups"),
            DeviceKind::Unknown => write!(f, "Unknown"),
        }
    }
}

impl DeviceKind {
    fn parse(value: &str) -> Self {
        let key = value.trim().to_lowercase();
        match key.as_str() {
            "mouse" => DeviceKind::Mouse,
            "headset" => DeviceKind::Headset,
            "gamepad" => DeviceKind::Gamepad,
            "keyboard" => DeviceKind::Keyboard,
            "speaker" => DeviceKind::Speaker,
            "phone" => DeviceKind::Phone,
            "bluetooth" => DeviceKind::Bluetooth,
            "laptop" => DeviceKind::Laptop,
            "ups" => DeviceKind::Ups,
            _ => DeviceKind::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionType {
    Wireless24G,
    Bluetooth,
    Usb,
    Internal,
    PhoneLink,
    Unknown,
}

impl std::fmt::Display for ConnectionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectionType::Wireless24G => write!(f, "2.4 GHz"),
            ConnectionType::Bluetooth => write!(f, "Bluetooth"),
            ConnectionType::Usb => write!(f, "USB"),
            ConnectionType::Internal => write!(f, "Internal"),
            ConnectionType::PhoneLink => write!(f, "Phone Link"),
            ConnectionType::Unknown => write!(f, "Unknown"),
        }
    }
}

impl ConnectionType {
    fn parse(value: &str) -> Self {
        let key = value.trim();
        match key {
            "Wireless24G" => ConnectionType::Wireless24G,
            "Bluetooth" => ConnectionType::Bluetooth,
            "Usb" => ConnectionType::Usb,
            "Internal" => ConnectionType::Internal,
            "PhoneLink" => ConnectionType::PhoneLink,
            _ => ConnectionType::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChargeStatus {
    Discharging,
    Charging,
    Full,
    Sleeping,
    Disconnected,
    Paused,
    Unknown,
}

impl std::fmt::Display for ChargeStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChargeStatus::Discharging => write!(f, "Discharging"),
            ChargeStatus::Charging => write!(f, "Charging"),
            ChargeStatus::Full => write!(f, "Full"),
            ChargeStatus::Sleeping => write!(f, "Sleeping"),
            ChargeStatus::Disconnected => write!(f, "Disconnected"),
            ChargeStatus::Paused => write!(f, "Paused"),
            ChargeStatus::Unknown => write!(f, "Unknown"),
        }
    }
}

impl ChargeStatus {
    fn parse(value: &str) -> Self {
        match value {
            "Discharging" => ChargeStatus::Discharging,
            "Charging" => ChargeStatus::Charging,
            "Full" => ChargeStatus::Full,
            "Sleeping" => ChargeStatus::Sleeping,
            "Disconnected" => ChargeStatus::Disconnected,
            "Paused" => ChargeStatus::Paused,
            _ => ChargeStatus::Unknown,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatteryEta {
    pub minutes: u32,
    pub measured: bool,
}

impl BatteryEta {
    fn new(minutes: u32, measured: bool) -> Self {
        Self { minutes, measured }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatteryParts {
    pub left: Option<(u8, bool)>,
    pub right: Option<(u8, bool)>,
    pub case: Option<(u8, bool)>,
}

impl BatteryParts {
    fn lowest_earbud(&self) -> Option<(u8, bool)> {
        let candidates: Vec<(u8, bool)> =
            [self.left, self.right].into_iter().flatten().collect();
        if candidates.is_empty() {
            return None;
        }
        let mut best = candidates[0];
        for &c in &candidates[1..] {
            if c.0 < best.0 || (c.0 == best.0 && !c.1 && best.1) {
                best = c;
            }
        }
        Some(best)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceBattery {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub connection: ConnectionType,
    pub percent: Option<u8>,
    pub status: ChargeStatus,
    pub container_id: Option<String>,
    pub eta_minutes: Option<BatteryEta>,
    pub since_charge_mins: Option<u32>,
    pub battery_parts: Option<BatteryParts>,
    pub history_points: Vec<u8>,
    pub last_seen: f64,
}

impl DeviceBattery {
    pub fn is_charging(&self) -> bool {
        self.status == ChargeStatus::Charging
    }

    pub fn is_inactive(&self) -> bool {
        matches!(
            self.status,
            ChargeStatus::Sleeping | ChargeStatus::Disconnected | ChargeStatus::Paused
        )
    }

    pub fn has_stable_identity(&self) -> bool {
        !self.id.starts_with("xinput:")
    }
}

#[derive(Clone, Default)]
struct Snapshot {
    devices: Vec<DeviceBattery>,
}

struct BatteryState {
    snapshot: Option<Snapshot>,
}

pub struct BatteryPlugin {
    state: Arc<std::sync::Mutex<BatteryState>>,
    history: Arc<std::sync::Mutex<BatteryHistory>>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl BatteryPlugin {
    pub fn new() -> Self {
        let state = Arc::new(std::sync::Mutex::new(BatteryState {
            snapshot: None,
        }));
        let history = Arc::new(std::sync::Mutex::new(BatteryHistory::default()));
        let stop = Arc::new(AtomicBool::new(false));

        set_poll_stop(Arc::clone(&stop));

        let thread_state = Arc::clone(&state);
        let thread_history = Arc::clone(&history);
        let thread_stop = Arc::clone(&stop);

        let join = thread::Builder::new()
            .name("battery-poller".into())
            .spawn(move || {
                let interval = Duration::from_secs(15);
                while !thread_stop.load(Ordering::Relaxed) {
                    let start = Instant::now();
                    let mut history = thread_history.lock().unwrap();
                    let devices = poll_all_devices(&mut *history);

                    if let Ok(mut state) = thread_state.lock() {
                        state.snapshot = Some(Snapshot { devices });
                    }

                    let elapsed = start.elapsed();
                    if elapsed < interval {
                        thread::sleep(interval - elapsed);
                    }
                }
            })
            .ok();

        Self { state, history, stop, join }
    }

    fn snapshot(&self) -> Option<Vec<DeviceBattery>> {
        self.state
            .lock()
            .ok()
            .map(|s| s.snapshot.as_ref().cloned().unwrap_or_default().devices)
    }
}

impl Plugin for BatteryPlugin {
    fn id(&self) -> &'static str {
        "battery"
    }

    fn name(&self) -> &'static str {
        "Battery"
    }

    fn icon(&self) -> &'static str {
        "battery"
    }

    fn priority(&self) -> i32 {
        20
    }

    fn header(&self) -> Header {
        let devices = self.snapshot();
        match devices.as_ref() {
            None => Header {
                label: "Battery -".into(),
                status: Some(Status::Muted),
                ..Default::default()
            },
            Some(devs) => {
                let lowest = devs.iter().filter_map(|d| d.percent).min();
                match lowest {
                    None => Header {
                        label: "Battery -".into(),
                        status: Some(Status::Muted),
                        ..Default::default()
                    },
                    Some(pct) => {
                        let status = if pct < 20 {
                            Status::Danger
                        } else if pct < 40 {
                            Status::Warning
                        } else {
                            Status::Success
                        };
                        Header {
                            label: format!("Battery {pct}%"),
                            status: Some(status),
                            subtext: format!(
                                "{} device{}",
                                devs.len(),
                                if devs.len() == 1 { "" } else { "s" }
                            ),
                            ..Default::default()
                        }
                    }
                }
            }
        }
    }

    fn actions(&self) -> Vec<crate::plugin::ActionSpec> {
        vec![crate::plugin::ActionSpec::enabled(
            "refresh",
            "\u{21BB}",
            "Refresh devices",
        )]
    }

    fn perform(&mut self, action: &str, _cx: &mut Context<DockView>) {
        if action == "refresh" {
            let mut history = self.history.lock().unwrap();
            let devices = poll_all_devices(&mut *history);
            if let Ok(mut state) = self.state.lock() {
                state.snapshot = Some(Snapshot { devices });
            }
        }
    }

    fn tile_title(&self) -> String {
        match self.snapshot() {
            Some(devs) if !devs.is_empty() => {
                let names: Vec<&str> = devs.iter().map(|d| d.name.as_str()).collect();
                if names.len() == 1 {
                    names[0].to_string()
                } else {
                    format!("{} devices", names.len())
                }
            }
            _ => "No battery devices".into(),
        }
    }

    fn tile_subtitle(&self) -> String {
        match self.snapshot() {
            Some(devs) => {
                let lowest = devs.iter().filter_map(|d| d.percent).min();
                match lowest {
                    Some(pct) => format!("Lowest {pct}%"),
                    None => "--".into(),
                }
            }
            None => "--".into(),
        }
    }

    fn render_detail(&self, _cx: &mut Context<DockView>) -> AnyElement {
        let devices = self.snapshot().unwrap_or_default();
        gpui::div()
            .flex()
            .flex_col()
            .gap(gpui::px(6.))
            .children(
                devices
                    .into_iter()
                    .map(|d| {
                        let pct = d.percent.unwrap_or(0);
                        gpui::div()
                            .flex()
                            .justify_between()
                            .child(SharedString::from(d.name))
                            .child(SharedString::from(format!("{pct}%")))
                            .into_any_element()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any_element()
    }

    fn detail_height(&self) -> f32 {
        200.0
    }

    fn dispose(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn poll_all_devices(history: &mut BatteryHistory) -> Vec<DeviceBattery> {
    let mut devices: Vec<DeviceBattery> = Vec::new();

    for entry in enumerate_hid_devices() {
        if let Some(mut batt) = read_hid_device(&entry) {
            let kind_str = format!("{:?}", batt.kind);
            let (eta, since, points) = history.record_and_compute(
                &batt.id,
                &kind_str,
                batt.percent,
                &format!("{:?}", batt.status),
            );
            batt.eta_minutes = eta.map(|m| BatteryEta { minutes: m, measured: true });
            batt.since_charge_mins = since;
            batt.history_points = points;
            devices.push(batt);
        }
    }

    #[cfg(windows)]
    {
        for mut batt in poll_xinput_devices() {
            let kind_str = format!("{:?}", batt.kind);
            let (eta, since, points) = history.record_and_compute(
                &batt.id,
                &kind_str,
                batt.percent,
                &format!("{:?}", batt.status),
            );
            batt.eta_minutes = eta.map(|m| BatteryEta { minutes: m, measured: true });
            batt.since_charge_mins = since;
            batt.history_points = points;
            devices.push(batt);
        }
        for mut batt in poll_bluetooth_devices() {
            let kind_str = format!("{:?}", batt.kind);
            let (eta, since, points) = history.record_and_compute(
                &batt.id,
                &kind_str,
                batt.percent,
                &format!("{:?}", batt.status),
            );
            batt.eta_minutes = eta.map(|m| BatteryEta { minutes: m, measured: true });
            batt.since_charge_mins = since;
            batt.history_points = points;
            devices.push(batt);
        }
    }

    devices
}

fn classify_kind(name: &str, vid: u16, pid: u16) -> DeviceKind {
    let lower = name.to_lowercase();
    if lower.contains("mouse") || vid == 0x046D && (0xB000..=0xB0FF).contains(&pid) {
        return DeviceKind::Mouse;
    }
    if lower.contains("headset") || lower.contains("headphone") || lower.contains("earbud") {
        return DeviceKind::Headset;
    }
    if lower.contains("keyboard") || lower.contains("keyb") || lower.contains("mx keys") {
        return DeviceKind::Keyboard;
    }
    if lower.contains("gamepad") || lower.contains("controller") || lower.contains("xbox") {
        return DeviceKind::Gamepad;
    }
    if lower.contains("speaker") {
        return DeviceKind::Speaker;
    }
    if lower.contains("phone") {
        return DeviceKind::Phone;
    }
    DeviceKind::Unknown
}

fn connection_from_vid_pid(vid: u16, _pid: u16) -> ConnectionType {
    if vid == 0x046D {
        return ConnectionType::Wireless24G;
    }
    ConnectionType::Usb
}

static LOGITECH_SW_ID: AtomicU8 = AtomicU8::new(1);

fn next_logitech_id() -> u8 {
    let id = LOGITECH_SW_ID.fetch_add(1, Ordering::Relaxed);
    if id > 14 {
        LOGITECH_SW_ID.store(1, Ordering::Relaxed);
        1
    } else {
        id
    }
}

const LOGITECH_VID: u16 = 0x046D;
const SW_ID_MASK: u8 = 0x0F;

fn logitech_exchange(
    handle: &HidHandle,
    report_id: u8,
    report_len: usize,
    dev_idx: u8,
    feat_idx: u8,
    func_sw: u8,
    params: &[u8],
) -> Option<Vec<u8>> {
    let func_sw = (func_sw & !SW_ID_MASK) | next_logitech_id();
    let mut request = vec![0u8; report_len];
    request[0] = report_id;
    request[1] = dev_idx;
    request[2] = feat_idx;
    request[3] = func_sw;
    for (index, &value) in params.iter().enumerate() {
        if 4 + index < report_len {
            request[4 + index] = value;
        }
    }
    handle.flush_queue();
    if !handle.write_overlapped(&request, 150) {
        return None;
    }
    let mut reply = vec![0u8; report_len.max(20)];
    let deadline = Instant::now() + Duration::from_millis(150);
    loop {
        if Instant::now() >= deadline {
            return None;
        }
        let remaining = deadline.duration_since(Instant::now()).as_millis().max(1) as u32;
        match handle.read_overlapped(&mut reply, remaining) {
            Some(length) => {
                if length < 7 {
                    continue;
                }
                let r0 = reply[0];
                let expected_r0 = if report_id == 0x11 { 0x10 } else { report_id };
                if r0 != report_id && r0 != expected_r0 {
                    continue;
                }
                if reply[1] != dev_idx && !(dev_idx == 0xFF && reply[1] == 0x00) {
                    continue;
                }
                if reply[2] == 0x8F || reply[2] == 0xFF {
                    if reply[3] == feat_idx && reply[4] == func_sw {
                        return None;
                    }
                    continue;
                }
                if reply[2] == feat_idx && reply[3] == func_sw {
                    let end = if r0 == 0x10 { 7 } else { length };
                    return Some(reply[..end.min(reply.len())].to_vec());
                }
            }
            None => continue,
        }
    }
}

fn logitech_find_feature(
    handle: &HidHandle,
    report_id: u8,
    report_len: usize,
    dev_idx: u8,
    feature_id: u16,
) -> Option<u8> {
    let reply = logitech_exchange(
        handle,
        report_id,
        report_len,
        dev_idx,
        0x00,
        0x0A,
        &[(feature_id >> 8) as u8, feature_id as u8],
    );
    let reply = reply?;
    if reply.len() < 5 || reply[4] == 0 {
        return None;
    }
    Some(reply[4])
}

fn voltage_to_percent(mv: u16) -> u8 {
    let table: [(u16, u8); 11] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3500, 0),
    ];
    if mv >= table[0].0 {
        return 100;
    }
    for i in 0..table.len() - 1 {
        let (high, high_pct) = table[i];
        let (low, low_pct) = table[i + 1];
        if mv >= low {
            return low_pct + ((mv - low) * (high_pct - low_pct) as u16 / (high - low)) as u8;
        }
    }
    0
}

fn decode_battery(percent: u8, state: u8) -> Option<(u8, ChargeStatus)> {
    if percent > 100 {
        return None;
    }
    let status = match state {
        0 => ChargeStatus::Discharging,
        1 => ChargeStatus::Charging,
        2 => ChargeStatus::Charging,
        3 => ChargeStatus::Full,
        4 => ChargeStatus::Charging,
        _ => return None,
    };
    if state == 0 && percent == 0 {
        return None;
    }
    Some((percent, status))
}

fn read_logitech_battery_at_index(
    handle: &HidHandle,
    report_id: u8,
    report_len: usize,
    dev_idx: u8,
) -> Option<(u8, ChargeStatus)> {
    for (feature_id, function) in [(0x1004u16, 0x1Au8), (0x1000u16, 0x0Au8)] {
        let feature = logitech_find_feature(handle, report_id, report_len, dev_idx, feature_id)?;
        let reply = logitech_exchange(handle, report_id, report_len, dev_idx, feature, function, &[]);
        let reply = reply?;
        if reply.len() >= 7 {
            if let Some(decoded) = decode_battery(reply[4], reply[6]) {
                return Some(decoded);
            }
        }
    }
    let feature = logitech_find_feature(handle, report_id, report_len, dev_idx, 0x1001)?;
    let reply = logitech_exchange(handle, report_id, report_len, dev_idx, feature, 0x0A, &[]);
    let reply = reply?;
    if reply.len() < 7 {
        return None;
    }
    let millivolts = ((reply[4] as u16) << 8) | reply[5] as u16;
    if !(3000..=4500).contains(&millivolts) {
        return None;
    }
    let percent = voltage_to_percent(millivolts);
    let flags = reply[6];
    if flags & 0x80 != 0 {
        if (flags & 0x07) == 2 || percent >= 100 {
            return Some((percent, ChargeStatus::Full));
        }
        return Some((percent, ChargeStatus::Charging));
    }
    Some((percent, ChargeStatus::Discharging))
}

fn logitech_is_bluetooth(entry: &HidDeviceEntry) -> bool {
    let path = entry.path_str.to_lowercase();
    path.ends_with("bt")
        || (0xB012..=0xB0FF).contains(&entry.pid)
        || (0xB317..=0xB3FF).contains(&entry.pid)
}

fn classify_logitech_kind(name: &str) -> DeviceKind {
    let lowered = name.to_lowercase();
    let headset_keywords = [
        "headset", "g733", "g435", "g533", "g535", "g933", "g935", "astro", "zone",
    ];
    let keyboard_keywords = ["keyboard", "mx keys", "g915", "k380"];
    if headset_keywords.iter().any(|w| lowered.contains(w)) {
        return DeviceKind::Headset;
    }
    if keyboard_keywords.iter().any(|w| lowered.contains(w)) {
        return DeviceKind::Keyboard;
    }
    DeviceKind::Mouse
}

fn read_logitech_device(entry: &HidDeviceEntry) -> Option<DeviceBattery> {
    let (report_id, report_len) = if (entry.output_len, entry.input_len) == (20, 20) {
        (0x11, 20usize)
    } else if (entry.output_len, entry.input_len) == (7, 7) {
        (0x10, 7usize)
    } else {
        return None;
    };

    let handle = HidHandle::open_rw_overlapped(&entry.path)?;
    let bluetooth = logitech_is_bluetooth(entry);
    let connection = if bluetooth {
        ConnectionType::Bluetooth
    } else {
        ConnectionType::Wireless24G
    };
    let base_name = if entry.product.is_empty() {
        format!("Logitech ({:04X})", entry.pid)
    } else {
        entry.product.clone()
    };
    let kind = classify_logitech_kind(&base_name);

    let indices: Vec<u8> = if bluetooth {
        vec![0xFF]
    } else {
        let mut v = vec![0xFFu8];
        v.extend(1..=6u8);
        v
    };

    for &index in &indices {
        if let Some((percent, status)) = read_logitech_battery_at_index(&handle, report_id, report_len, index) {
            let id = entry.stable_id(format!("logitech:{:04x}:{}", entry.pid, index));
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64();
            return Some(DeviceBattery {
                id,
                name: base_name,
                kind,
                connection,
                percent: Some(percent),
                status,
                container_id: entry.container_id.clone(),
                eta_minutes: None,
                since_charge_mins: None,
                battery_parts: None,
                history_points: Vec::new(),
                last_seen: now,
            });
        }
    }

    None
}

fn read_hid_device(entry: &HidDeviceEntry) -> Option<DeviceBattery> {
    let vid = entry.vid;
    let pid = entry.pid;
    let name = if entry.product.is_empty() {
        "Unknown Device".to_string()
    } else {
        entry.product.clone()
    };

    // Logitech HID++ battery protocol
    if vid == LOGITECH_VID {
        if let Some(batt) = read_logitech_device(entry) {
            return Some(batt);
        }
    }

    let handle = HidHandle::open_feature(&entry.path)?;

    let mut buf = [0u8; 64];

    // Pattern 1: Feature report 0x00, byte 1 = percent
    buf[0] = 0x00;
    if handle.get_feature(&mut buf) && buf.len() > 1 {
        let pct = buf[1];
        if pct > 0 && pct <= 100 {
            return Some(make_device(vid, pid, &name, &entry, pct, entry.container_id.clone()));
        }
    }

    // Pattern 2: Feature report 0x01, byte 1 = percent
    buf[0] = 0x01;
    if handle.get_feature(&mut buf) && buf.len() > 1 {
        let pct = buf[1];
        if pct > 0 && pct <= 100 {
            return Some(make_device(vid, pid, &name, &entry, pct, entry.container_id.clone()));
        }
    }

    None
}

fn make_device(
    vid: u16,
    pid: u16,
    name: &str,
    entry: &HidDeviceEntry,
    percent: u8,
    container_id: Option<String>,
) -> DeviceBattery {
    let kind = classify_kind(name, vid, pid);
    let connection = connection_from_vid_pid(vid, pid);
    let id = entry.stable_id(format!("hid:{vid:04x}:{pid:04x}"));
    DeviceBattery {
        id,
        name: name.to_string(),
        kind,
        connection,
        percent: Some(percent),
        status: ChargeStatus::Discharging,
        container_id,
        eta_minutes: None,
        since_charge_mins: None,
        battery_parts: None,
        history_points: Vec::new(),
        last_seen: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64(),
    }
}

#[cfg(windows)]
fn poll_xinput_devices() -> Vec<DeviceBattery> {
    use std::ffi::{CString, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{PCSTR, PCWSTR};

    type XInputGetBatteryInfoFn =
        unsafe extern "system" fn(u32, u8, *mut XInputBatteryInformation) -> u32;

    #[repr(C)]
    #[derive(Debug, Copy, Clone)]
    struct XInputBatteryInformation {
        battery_type: u8,
        battery_level: u8,
    }

    const BATTERY_DEVTYPE_GAMEPAD: u8 = 0;
    const BATTERY_TYPE_ALKALINE: u8 = 1;
    const BATTERY_TYPE_NIMH: u8 = 2;
    const BATTERY_LEVEL_EMPTY: u8 = 0;
    const BATTERY_LEVEL_LOW: u8 = 1;
    const BATTERY_LEVEL_MEDIUM: u8 = 2;
    const BATTERY_LEVEL_FULL: u8 = 3;

    let mut devices = Vec::new();

    let name: Vec<u16> = OsStr::new("xinput1_4.dll")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let xinput_lib = unsafe { GetModuleHandleW(PCWSTR::from_raw(name.as_ptr())) };

    let lib = match xinput_lib {
        Ok(hm) => hm,
        Err(_) => return devices,
    };

    let proc_name = CString::new("XInputGetBatteryInformation").unwrap();
    let get_battery_info: Option<XInputGetBatteryInfoFn> = unsafe {
        GetProcAddress(lib, PCSTR::from_raw(proc_name.as_ptr() as *const u8))
            .map(|p| std::mem::transmute(p))
    };

    let Some(get_battery_info) = get_battery_info else {
        return devices;
    };

    for index in 0..4u32 {
        unsafe {
            let mut info: XInputBatteryInformation = std::mem::zeroed();
            let result = get_battery_info(index, BATTERY_DEVTYPE_GAMEPAD, &mut info);
            if result != ERROR_SUCCESS.0 {
                continue;
            }

            let percent = match (info.battery_type, info.battery_level) {
                (BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH, BATTERY_LEVEL_EMPTY) => Some(5),
                (BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH, BATTERY_LEVEL_LOW) => Some(25),
                (BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH, BATTERY_LEVEL_MEDIUM) => Some(65),
                (BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH, BATTERY_LEVEL_FULL) => Some(100),
                _ => None,
            };

            let Some(pct) = percent else {
                continue;
            };

            devices.push(DeviceBattery {
                id: format!("xinput:{index}"),
                name: "Xbox Wireless Controller".to_string(),
                kind: DeviceKind::Gamepad,
                connection: ConnectionType::Wireless24G,
                percent: Some(pct),
                status: ChargeStatus::Discharging,
                container_id: None,
                eta_minutes: None,
                since_charge_mins: None,
                battery_parts: None,
                history_points: Vec::new(),
                last_seen: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64(),
            });
        }
    }

    devices
}

#[cfg(windows)]
fn poll_bluetooth_devices() -> Vec<DeviceBattery> {
    use windows::Win32::Devices::Bluetooth::*;
    use windows::Win32::Foundation::*;

    let mut devices = Vec::new();

    unsafe {
        let mut flags: BLUETOOTH_FIND_RADIO_PARAMS = std::mem::zeroed();
        flags.dwSize = std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32;

        let mut h_radio: HANDLE = INVALID_HANDLE_VALUE;
        if let Ok(radio_find) = BluetoothFindFirstRadio(&mut flags, &mut h_radio) {
            loop {
                let mut params: BLUETOOTH_DEVICE_SEARCH_PARAMS = std::mem::zeroed();
                params.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32;
                params.cTimeoutMultiplier = 4;
                params.fReturnAuthenticated = true.into();
                params.fReturnRemembered = true.into();
                params.fReturnUnknown = false.into();
                params.fReturnConnected = true.into();
                params.hRadio = h_radio;

                let mut device_info: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
                device_info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;

                if let Ok(find_handle) = BluetoothFindFirstDevice(&mut params, &mut device_info) {
                    loop {
                        if device_info.fConnected.as_bool() {
                            let name = String::from_utf16_lossy(
                                &device_info.szName[..device_info
                                    .szName
                                    .iter()
                                    .position(|&c| c == 0)
                                    .unwrap_or(device_info.szName.len())],
                            )
                            .trim()
                            .to_string();

                            if !name.is_empty() {
                                let kind = classify_kind(&name, 0, 0);

                                let id = format!(
                                    "bt:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                                    device_info.Address.Anonymous.rgBytes[0],
                                    device_info.Address.Anonymous.rgBytes[1],
                                    device_info.Address.Anonymous.rgBytes[2],
                                    device_info.Address.Anonymous.rgBytes[3],
                                    device_info.Address.Anonymous.rgBytes[4],
                                    device_info.Address.Anonymous.rgBytes[5]
                                );

                                devices.push(DeviceBattery {
                                    id,
                                    name,
                                    kind,
                                    connection: ConnectionType::Bluetooth,
                                    percent: None,
                                    status: ChargeStatus::Discharging,
                                    container_id: None,
                                    eta_minutes: None,
                                    since_charge_mins: None,
                                    battery_parts: None,
                                    history_points: Vec::new(),
                                    last_seen: std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_secs_f64(),
                                });
                            }
                        }

                        if BluetoothFindNextDevice(find_handle, &mut device_info).is_err() {
                            break;
                        }
                    }
                    let _ = BluetoothFindDeviceClose(find_handle);
                }

                if BluetoothFindNextRadio(radio_find, &mut h_radio).is_err() {
                    break;
                }
            }
            let _ = BluetoothFindRadioClose(radio_find);
        }
    }

    devices
}

fn normalize_device_name(name: &str) -> String {
    let mut value = name.trim().to_lowercase();
    let suffixes = [
        " hyperpolling wireless dongle",
        " wireless dongle",
        " wireless receiver",
        " 4k dongle",
        " 8k dongle",
        " dongle",
        " receiver",
        " (wired)",
        " (wireless)",
        " (2.4g)",
        " 2.4g",
        " wired",
        " usb",
    ];
    let mut changed = true;
    while changed {
        changed = false;
        for suffix in &suffixes {
            if value.ends_with(suffix) {
                value = value[..value.len() - suffix.len()].trim().to_string();
                changed = true;
            }
        }
    }
    value
}

fn physical_id_hash(key: &str) -> u64 {
    let mut value: u64 = 0xCBF29CE484222325;
    for byte in key.to_lowercase().bytes() {
        value ^= byte as u64;
        value = value.wrapping_mul(0x100000001B3);
    }
    value
}

fn stable_id(model_id: &str, physical_key: &str) -> String {
    let hash = physical_id_hash(physical_key);
    format!("{model_id}@{hash:016x}")
}
