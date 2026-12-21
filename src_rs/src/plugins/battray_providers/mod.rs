pub mod asus;
pub mod bluetooth;
pub mod community;
pub mod compx;
pub mod controllers;
pub mod corsair;
pub mod custom_profiles;
pub mod galaxy_buds;
pub mod hyperx;
pub mod logitech;
pub mod meetion;
pub mod nothing_ear;
pub mod oem;
pub mod phone_link;
pub mod power;
pub mod razer;
pub mod rfcomm;
pub mod sonix;
pub mod sony;
mod sony_headphones;
pub mod standard_hid;
pub mod steelseries;
pub mod vendor_gamepads;
pub mod wake_events;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::diagnostics;
use crate::hid_util::{enumerate_hid_devices, physical_id_hash, poll_stopped};
use crate::history::BatteryHistory;
use crate::model::{ChargeStatus, ConnectionType, DeviceBattery, DeviceKind};

use std::collections::HashSet;
use tokio::task::spawn_blocking;

/// No-op pause check: the simplified poller does not support per-device pausing.
pub(crate) fn paused_hid(_blocked: &HashSet<&str>, _key: &str) -> bool {
    false
}

/// Normalize a device name so wired USB and 2.4 GHz wireless dongle interfaces of the
/// same physical hardware merge cleanly into one card.
fn normalize_device_name(name: &str) -> String {
    let mut s = name.trim().to_ascii_lowercase();
    for suffix in [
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
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    s
}

fn device_priority(d: &DeviceBattery) -> (u8, u8, u8, u8) {
    let awake = u8::from(!d.is_inactive());
    let active_charge = u8::from(matches!(
        d.status,
        ChargeStatus::Charging | ChargeStatus::Full
    ));
    let has_pct = u8::from(d.percent.is_some());
    let wired = u8::from(d.connection == ConnectionType::Usb);
    (awake, active_charge, has_pct, wired)
}

fn merge_readings(first: DeviceBattery, second: DeviceBattery) -> DeviceBattery {
    let detail = |dev: &DeviceBattery| {
        !dev.is_inactive()
            && dev
                .battery_parts
                .and_then(|parts| parts.lowest_earbud())
                .is_some()
    };
    let (mut chosen, alternative) = if (detail(&second), device_priority(&second))
        > (detail(&first), device_priority(&first))
    {
        (second, first)
    } else {
        (first, second)
    };
    if !chosen.is_inactive()
        && !alternative.is_inactive()
        && let Some(other) = alternative.battery_parts
    {
        let parts = chosen.battery_parts.get_or_insert_with(Default::default);
        parts.left = parts.left.or(other.left);
        parts.right = parts.right.or(other.right);
        parts.case = parts.case.or(other.case);
    }
    if detail(&chosen)
        && let Some((percent, charging)) =
            chosen.battery_parts.and_then(|parts| parts.lowest_earbud())
    {
        chosen.percent = Some(percent);
        chosen.status = match (charging, percent, chosen.status) {
            (true, 100, _) => ChargeStatus::Full,
            (true, _, _) => ChargeStatus::Charging,
            (false, _, ChargeStatus::Unknown) => ChargeStatus::Unknown,
            _ => ChargeStatus::Discharging,
        };
    }
    chosen
}

fn deduplicate_physical_devices(devices: Vec<DeviceBattery>) -> Vec<DeviceBattery> {
    let mut by_id = HashMap::<String, DeviceBattery>::new();
    for dev in devices {
        if let Some(same) = by_id.get_mut(&dev.id) {
            *same = merge_readings(same.clone(), dev);
        } else {
            by_id.insert(dev.id.clone(), dev);
        }
    }
    by_id.into_values().collect()
}

/// Secondary dedup: the same physical peripheral can surface under several ids
/// (e.g. a Logitech keyboard both as a Bluetooth device and as a receiver slot,
/// or two HID collections that share no container id). Merge devices that share
/// a normalized name and kind into one card, keeping the most representative
/// reading so the same MX Keys S never shows twice.
fn deduplicate_by_name(devices: Vec<DeviceBattery>) -> Vec<DeviceBattery> {
    let mut by_key: HashMap<(String, DeviceKind), DeviceBattery> = HashMap::new();
    for dev in devices {
        let key = (normalize_device_name(&dev.name), dev.kind);
        let is_better = |cur: &DeviceBattery, cand: &DeviceBattery| -> bool {
            let cur_active = u8::from(!cur.is_inactive());
            let cand_active = u8::from(!cand.is_inactive());
            if cand_active != cur_active {
                return cand_active > cur_active;
            }
            let cur_pct = u8::from(cur.percent.is_some());
            let cand_pct = u8::from(cand.percent.is_some());
            if cand_pct != cur_pct {
                return cand_pct > cur_pct;
            }
            // Prefer a known charging status (Discharging/Charging/Full) over
            // Unknown, so a Logitech HID++ reading wins over a generic
            // standard_hid reading for the same device.
            let cur_known = u8::from(!matches!(cur.status, ChargeStatus::Unknown));
            let cand_known = u8::from(!matches!(cand.status, ChargeStatus::Unknown));
            if cur_known != cand_known {
                return cand_known > cur_known;
            }
            cand.last_seen > cur.last_seen
        };
        if let Some(cur) = by_key.get_mut(&key) {
            if is_better(cur, &dev) {
                *cur = dev;
            }
        } else {
            by_key.insert(key, dev);
        }
    }
    by_key.into_values().collect()
}

#[allow(dead_code)]
pub(crate) fn assign_physical_ids(devices: &mut [DeviceBattery]) -> Vec<(String, String)> {
    let mut legacy_ids = Vec::new();
    for dev in devices {
        let id = if let Some((legacy, instance)) = dev.id.split_once('@') {
            let id = if legacy.starts_with("logitech:") && dev.connection != ConnectionType::Bluetooth {
                let slot = legacy.rsplit(':').next().unwrap_or(legacy);
                format!("hid:{instance}:{slot}")
            } else {
                format!("hid:{instance}")
            };
            legacy_ids.push((legacy.to_string(), id.clone()));
            id
        } else if let Some(container) = &dev.container_id
            && dev.id.starts_with("bt:")
        {
            let id = format!("hid:{:016x}", physical_id_hash(container));
            legacy_ids.push((dev.id.clone(), id.clone()));
            id
        } else {
            continue;
        };
        dev.id = id;
    }
    legacy_ids.sort_unstable();
    legacy_ids.dedup();
    legacy_ids
}

/// A device that has not been successfully polled within this many seconds is dropped
/// from the sleep cache so a peripheral turned off or unplugged stops lingering.
/// Five minutes gives intermittent receivers (e.g. Logitech Bolt) time to recover
/// without the card vanishing and the sparkline restarting from zero.
const IDLE_TTL_SEC: u64 = 300;

/// Stateful poller that merges all battray-compatible providers, deduplicates by
/// device id, and tracks history/sparkline data for each device.
pub struct DevicePoller {
    last_known: HashMap<String, DeviceBattery>,
    viper_v3_pro: razer::ViperV3ProIdentity,
    history: BatteryHistory,
}

impl DevicePoller {
    pub fn new(history: BatteryHistory) -> Self {
        Self {
            last_known: HashMap::new(),
            viper_v3_pro: razer::ViperV3ProIdentity::default(),
            history,
        }
    }

    #[allow(dead_code)]
    pub fn poll_all(&mut self) -> Vec<DeviceBattery> {
        if poll_stopped() {
            return Vec::new();
        }

        let hid_devices = enumerate_hid_devices();
        diagnostics::inventory(&hid_devices);

        let mut devices: Vec<DeviceBattery> = Vec::new();
        let blocked: HashSet<&str> = HashSet::new();

        // Specific HID hardware providers first (richer telemetry)
        self.viper_v3_pro.retain_connected(&hid_devices);
        devices.extend(diagnostics::probe_named("Razer", || {
            razer::poll_razer(&hid_devices, &mut self.viper_v3_pro)
        }));
        devices.extend(diagnostics::probe_named("ASUS", || asus::poll_asus(&hid_devices)));
        devices.extend(diagnostics::probe_named("OEM", || oem::poll(&hid_devices)));
        devices.extend(diagnostics::probe_named("SONiX", || sonix::poll(&hid_devices)));
        devices.extend(diagnostics::probe_named("CompX", || compx::poll_compx(&hid_devices)));
        devices.extend(diagnostics::probe_named("SteelSeries", || {
            steelseries::poll_steelseries(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("Corsair", || {
            corsair::poll_corsair(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("HyperX", || {
            hyperx::poll_hyperx(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("Sony", || sony::poll_sony(&hid_devices)));
        devices.extend(diagnostics::probe_named("Logitech", || {
            logitech::poll_logitech(&hid_devices, &blocked)
        }));
        devices.extend(diagnostics::probe_named("Meetion", || {
            meetion::poll_meetion(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("Community", || {
            community::poll_community(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("USB power", || {
            power::poll_power(&hid_devices, true)
        }));
        devices.extend(diagnostics::probe_named("Vendor gamepads", || {
            vendor_gamepads::poll(&hid_devices)
        }));
        devices.extend(diagnostics::probe_named("Controllers", || {
            controllers::poll_controllers(&hid_devices)
        }));
        if poll_stopped() {
            return Vec::new();
        }
        devices.extend(bluetooth::poll_bluetooth(&blocked));
        if poll_stopped() {
            return Vec::new();
        }
        devices.extend(custom_profiles::poll_custom_profiles(&hid_devices, &devices));
        if poll_stopped() {
            return Vec::new();
        }
        devices.extend(standard_hid::poll(&hid_devices, &devices));
        if poll_stopped() {
            return Vec::new();
        }
        if let Some(pl) = phone_link::poll() {
            devices.push(pl);
        }

        devices = self.finalize_devices(devices);
        devices
    }

    /// Async variant of `poll_all` that runs all independent HID and Bluetooth
    /// providers concurrently on the blocking thread pool instead of
    /// sequentially. Razer (stateful, needs `&mut self`) runs synchronously;
    /// `standard_hid` runs after the concurrent batch so it can dedup against
    /// already-collected devices.
    pub async fn poll_all_async(&mut self) -> Vec<DeviceBattery> {
        if poll_stopped() {
            return Vec::new();
        }

        let hid_devices = Arc::new(enumerate_hid_devices());
        diagnostics::inventory(&hid_devices);

        let mut devices: Vec<DeviceBattery> = Vec::new();

        // Razer needs &mut self; run synchronously.
        self.viper_v3_pro.retain_connected(&hid_devices);
        devices.extend(razer::poll_razer(&hid_devices, &mut self.viper_v3_pro));

        // All independent providers run concurrently.
        let mut handles: Vec<tokio::task::JoinHandle<Vec<DeviceBattery>>> = Vec::new();

        macro_rules! spawn_provider {
            ($hid:expr, $call:expr) => {
                let hid = Arc::clone($hid);
                handles.push(spawn_blocking(move || $call(&hid)));
            };
        }

        spawn_provider!(&hid_devices, asus::poll_asus);
        spawn_provider!(&hid_devices, oem::poll);
        spawn_provider!(&hid_devices, sonix::poll);
        spawn_provider!(&hid_devices, compx::poll_compx);
        spawn_provider!(&hid_devices, steelseries::poll_steelseries);
        spawn_provider!(&hid_devices, corsair::poll_corsair);
        spawn_provider!(&hid_devices, hyperx::poll_hyperx);
        spawn_provider!(&hid_devices, sony::poll_sony);
        spawn_provider!(&hid_devices, meetion::poll_meetion);
        spawn_provider!(&hid_devices, community::poll_community);
        spawn_provider!(&hid_devices, vendor_gamepads::poll);
        spawn_provider!(&hid_devices, controllers::poll_controllers);

        // logitech needs an extra blocked arg; power needs an extra bool arg.
        let hid = Arc::clone(&hid_devices);
        handles.push(spawn_blocking(move || logitech::poll_logitech(&hid, &HashSet::new())));
        let hid = Arc::clone(&hid_devices);
        handles.push(spawn_blocking(move || power::poll_power(&hid, true)));

        // Bluetooth does its own SetupDi enumeration; independent of hid_devices.
        handles.push(spawn_blocking(move || bluetooth::poll_bluetooth(&HashSet::new())));

        for handle in handles {
            if let Ok(devs) = handle.await {
                devices.extend(devs);
            }
        }

        if poll_stopped() {
            return Vec::new();
        }

        devices.extend(custom_profiles::poll_custom_profiles(&hid_devices, &devices));

        if poll_stopped() {
            return Vec::new();
        }

        devices.extend(standard_hid::poll(&hid_devices, &devices));

        if poll_stopped() {
            return Vec::new();
        }

        if let Some(pl) = phone_link::poll() {
            devices.push(pl);
        }

        self.finalize_devices(devices)
    }

    /// Shared post-processing: dedup, retain connected only, history/ETA, idle TTL prune, sort.
    /// Devices that go Disconnected/Sleeping are kept for IDLE_TTL_SEC (5 min) so an
    /// intermittent receiver does not make the card and its sparkline vanish instantly.
    fn finalize_devices(&mut self, mut devices: Vec<DeviceBattery>) -> Vec<DeviceBattery> {
        devices = deduplicate_physical_devices(devices);
        devices = deduplicate_by_name(devices);

        let now = Instant::now();
        for dev in &mut devices {
            if !dev.has_stable_identity() {
                continue;
            }
            let key = format!("device:{}", dev.id);
            let (eta, since, points) = self.history.record_and_compute(
                &key,
                dev.kind.as_str(),
                dev.percent,
                dev.status.label(),
            );
            dev.eta_minutes = eta.map(|m| crate::model::BatteryEta::Measured(m));
            dev.since_charge_mins = since;
            dev.history_points = points;
            if dev.percent.is_some() {
                self.last_known.insert(dev.id.clone(), dev.clone());
            }
        }

        // Resurrect recently-seen devices that are momentarily absent from the poll
        // (e.g. a Logitech receiver slot that failed to answer this cycle). They stay
        // listed with their last-known values until IDLE_TTL_SEC elapses.
        let mut seen_ids: HashSet<String> = devices.iter().map(|d| d.id.clone()).collect();
        let mut resurrected: Vec<DeviceBattery> = Vec::new();
        for (id, dev) in &self.last_known {
            if !seen_ids.contains(id)
                && now.duration_since(dev.last_seen).as_secs() <= IDLE_TTL_SEC
            {
                resurrected.push(dev.clone());
                seen_ids.insert(id.clone());
            }
        }
        devices.extend(resurrected);

        // Prune the sleep cache: drop anything not seen in the last 5 minutes.
        self.last_known.retain(|id, dev| {
            seen_ids.contains(id) || now.duration_since(dev.last_seen).as_secs() <= IDLE_TTL_SEC
        });

        devices.sort_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        devices
    }
}

impl Default for DevicePoller {
    fn default() -> Self {
        Self::new(BatteryHistory::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn normalizes_dongle_suffixes() {
        assert_eq!(
            normalize_device_name("Razer Viper V2 Pro Wireless Dongle"),
            normalize_device_name("Razer Viper V2 Pro")
        );
    }

    #[test]
    fn merges_duplicate_devices_sharing_name_and_kind() {
        let now = Instant::now();
        let mut a = DeviceBattery {
            id: "hid:aaaa:1".into(),
            name: "MX Keys S".into(),
            kind: DeviceKind::Keyboard,
            connection: ConnectionType::Bluetooth,
            percent: None,
            status: ChargeStatus::Discharging,
            container_id: None,
            eta_minutes: None,
            since_charge_mins: None,
            battery_parts: None,
            history_points: Vec::new(),
            last_seen: now,
        };
        let mut b = a.clone();
        b.id = "hid:bbbb:1".into();
        b.percent = Some(90);
        b.status = ChargeStatus::Charging;

        let merged = deduplicate_by_name(vec![a, b]);
        assert_eq!(merged.len(), 1, "duplicate MX Keys S should merge into one card");
        assert_eq!(merged[0].percent, Some(90));
    }

    #[test]
    fn keeps_distinct_devices_with_same_kind_but_different_names() {
        let now = Instant::now();
        let mouse = |name: &str| DeviceBattery {
            id: format!("hid:{name}"),
            name: name.into(),
            kind: DeviceKind::Mouse,
            connection: ConnectionType::Bluetooth,
            percent: Some(50),
            status: ChargeStatus::Discharging,
            container_id: None,
            eta_minutes: None,
            since_charge_mins: None,
            battery_parts: None,
            history_points: Vec::new(),
            last_seen: now,
        };
        let merged = deduplicate_by_name(vec![mouse("G Pro X"), mouse("MX Keys S")]);
        assert_eq!(merged.len(), 2, "different devices must not be merged");
    }
}
