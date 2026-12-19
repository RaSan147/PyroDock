pub mod asus;
pub mod bluetooth;
pub mod community;
pub mod compx;
pub mod controllers;
pub mod corsair;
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
use std::time::{SystemTime, UNIX_EPOCH};

use crate::diagnostics;
use crate::hid_util::{enumerate_hid_devices, physical_id_hash, poll_stopped};
use crate::history::BatteryHistory;
use crate::model::{ChargeStatus, ConnectionType, DeviceBattery};

use std::collections::HashSet;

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

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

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
        devices.extend(standard_hid::poll(&hid_devices, &devices));
        if poll_stopped() {
            return Vec::new();
        }
        if let Some(pl) = phone_link::poll() {
            devices.push(pl);
        }

        devices = deduplicate_physical_devices(devices);

        // Record history and attach ETA/since/sparkline
        let now = now_unix();
        for dev in &mut devices {
            if !dev.has_stable_identity() {
                continue;
            }
            let key = format!("device:{}", dev.id);

            // Sleep cache: restore last known percent for sleeping devices
            if dev.percent.is_none() && dev.status == ChargeStatus::Sleeping {
                if let Some(prev) = self.last_known.get(&dev.id)
                    && prev.percent.is_some()
                {
                    dev.percent = prev.percent;
                } else if let Some(pct) =
                    self.history.last_known_percent(&key, now as i64, 24 * 3600)
                {
                    dev.percent = Some(pct);
                }
            }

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

        // Sort deterministically: Mouse -> Headset -> Gamepad -> Keyboard -> Speaker -> Phone -> Bluetooth, then by name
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

    #[test]
    fn normalizes_dongle_suffixes() {
        assert_eq!(
            normalize_device_name("Razer Viper V2 Pro Wireless Dongle"),
            normalize_device_name("Razer Viper V2 Pro")
        );
    }
}
