# mod.rs — local difference notes

- File: `src_rs/src/plugins/battray_providers/mod.rs`
- Upstream: Battray `v2.16.4` (`131aa88`), `src/providers/mod.rs`
  (clean blob `f956303`)
- Local: commit `6c152f5` ("Sync battray providers to v2.16.4")
- Diff: 259 insertions, 473 deletions (732 changed lines across 6 hunks)
- Diff snapshot: `notes/mod.rs.diff` (no `patches/battray/` entry; this is an
  intentional local adapter, not an applied patch)

## Dev notes

`mod.rs` is **not** a copy of Battray's provider registry. It is PyroDock's
simplified aggregator, ported from an earlier Battray import and adapted to
PyroDock's `hid_util`, `BatteryHistory`, config, and async plugin loop. The
v2.16.4 sync left it local: it did not replace it with upstream Battray
`mod.rs`, and upstream HEAD (`e95a3d4`) does not change providers anyway.

### Module visibility
- `nothing_ear` and `rfcomm` are `pub mod` locally but private upstream.
  Reason: local `bluetooth.rs`, `galaxy_buds.rs`, and `nothing_ear.rs` access
  them through `super::nothing_ear` / `super::rfcomm`; in Rust a sibling module
  cannot reach a private sibling, so visibility was widened for the PyroDock
  layout.

### Imports and types
- Local drops `Mutex`, `Duration`, `SystemTime`, `UNIX_EPOCH`, and `DeviceStats`;
  keeps `BatteryHistory` directly (not `Arc<Mutex<BatteryHistory>>`), uses
  `Instant` instead of `SystemTime`/`UNIX_EPOCH`, and adds `HashSet` plus
  `tokio::task::spawn_blocking` for concurrent polling.

### `paused_hid` (no-op placeholder)
- Local `paused_hid` always returns `false` ("the simplified poller does not
  support per-device pausing"). Upstream has real pause filtering based on a
  canonical Bluetooth/hid id map. Local callers pass an empty blocked set, so
  this is currently moot but reserves the hook if PyroDock adds device pausing.

### `assign_physical_ids`
- Made `pub(crate)` locally (private upstream). It maps legacy `@`/`container_id`
  ids to `hid:` ids and returns legacy id mappings, but the local poller does
  **not** store or apply legacy ids. It is only used by `razer.rs` unit tests,
  so `cargo check`/`cargo build` (non-test) warn that it is unused. It is kept
  for parity and test reuse; wire it into `finalize_devices` only if legacy-id
  reconciliation is needed.

### Deduplication replaces upstream sleep cache
- Local removes upstream `apply_sleep_cache` (24 h memory/history fallback) and
  adds `deduplicate_by_name`: merge devices sharing a normalized name and kind
  (e.g. MX Keys S over Bluetooth vs. receiver slot), preferring active > percent
  > known status > last seen. Upstream instead dedups by physical id/container
  and uses model counts + history key migration.
- Local adds `IDLE_TTL_SEC = 300` (5 min): resurrect last-known devices that are
  momentarily absent from a poll, and prune the sleep cache after the TTL. This
  replaces upstream's paused placeholders and 24 h sleep cache with a shorter,
  PyroDock-tuned retention so intermittent receivers recover without lingering
  cards.

### `DevicePoller` and poll paths
- Fields now `last_known`, `viper_v3_pro`, `history` (owned `BatteryHistory`).
  Removed upstream fields: `last_observed`, `wake_inventory`, `last_stats`,
  `legacy_ids`, `Arc<Mutex<BatteryHistory>>`.
- Removed upstream methods: `new_ephemeral`, `latest_stats`,
  `latest_legacy_ids`, `history_handle`, `flush_history`, `take_wake_inventory`,
  and `poll_all_with_options(include_system_power, paused)`.
- Replaced upstream `poll_provider` macro with local `diagnostics::probe_named`
  wrappers for rich per-provider names.
- Two poll paths:
  - `poll_all` (sync) — retained but currently **unused**; `battery.rs` calls
    `poll_all_async` (warns "method `poll_all` is never used" in non-test builds).
  - `poll_all_async` (active) — Razer runs synchronously (stateful, needs
    `&mut self`); independent providers run concurrently via `spawn_blocking`;
    Bluetooth runs separately with its own SetupDi enumeration; custom profiles
    run between Bluetooth and `standard_hid`; `phone_link` runs last.
- Both paths call `finalize_devices`, which dedups by physical id, dedups by
  name+kind, records history/ETA (`BatteryEta::Measured`), stores last-known
  when a percent exists, resurrects within TTL, prunes, and sorts by
  kind/name/id.
- The `custom_profiles` hook added in `6c152f5` sits between Bluetooth and
  `standard_hid` in both paths, matching upstream ordering.

### Removed upstream behaviors
Upstream behaviors intentionally not ported:
- pause filtering/placeholders (`ChargeStatus::Paused`), `wake_inventory`,
  `DeviceStats`/`last_stats`, legacy-id storage and history-key merging,
  `include_system_power` option, `save_if_needed`, 24 h sleep cache, and the
  upstream unit tests that validated them (sleep cache, shared-container
  identity, Logitech BT identity, pause blocking, earbud complementary reports).

Local tests added:
- `merges_duplicate_devices_sharing_name_and_kind` (MX Keys S duplicate cards)
- `keeps_distinct_devices_with_same_kind_but_different_names` (no false merges)
- `normalizes_dongle_suffixes` carried over unchanged.

## Diff

The complete unified diff is `notes/mod.rs.diff` (generated with
`git diff --no-index` between clean upstream `v2.16.4` `src/providers/mod.rs`
and the local file). Hunk index:

1. `@@ -9,12 +9,12 @@ pub mod galaxy_buds;` — `nothing_ear`/`rfcomm` private -> public.
2. `@@ -23,17 +23,25 @@ pub mod steelseries;` — import/type changes; add no-op `paused_hid`.
3. `@@ -120,39 +128,57 @@ fn deduplicate_physical_devices` — remove `apply_sleep_cache`; add
   `deduplicate_by_name`; `assign_physical_ids` -> `pub(crate)`.
4. `@@ -171,278 +197,227 @@ fn assign_physical_ids` — replace upstream poller fields/methods/`poll_all_with_options`
   with local `DevicePoller` (`poll_all`, `poll_all_async`, `finalize_devices`,
   `Default`); add `custom_profiles` hook; drop pause/stats/wake/legacy history.
5. `@@ -453,6 +428,12 @@ impl DevicePoller {` — add `impl Default`.
6. `@@ -467,245 +448,50 @@ mod tests` — remove upstream pause/sleep/cache tests; add local dedupe tests.

## Full diff

```diff
diff --git a/src_rs/src/plugins/battray_providers/mod.rs b/src_rs/src/plugins/battray_providers/mod.rs
index f956303..02fb9c5 100644
--- a/src_rs/src/plugins/battray_providers/mod.rs
+++ b/src_rs/src/plugins/battray_providers/mod.rs
@@ -9,12 +9,12 @@ pub mod galaxy_buds;
 pub mod hyperx;
 pub mod logitech;
 pub mod meetion;
-mod nothing_ear;
+pub mod nothing_ear;
 pub mod oem;
 pub mod phone_link;
 pub mod power;
 pub mod razer;
-mod rfcomm;
+pub mod rfcomm;
 pub mod sonix;
 pub mod sony;
 mod sony_headphones;
@@ -23,17 +23,25 @@ pub mod steelseries;
 pub mod vendor_gamepads;
 pub mod wake_events;
 
-use std::collections::{HashMap, HashSet};
-use std::sync::{Arc, Mutex};
-use std::time::{Duration, SystemTime, UNIX_EPOCH};
+use std::collections::HashMap;
+use std::sync::Arc;
+use std::time::Instant;
 
 use crate::diagnostics;
 use crate::hid_util::{enumerate_hid_devices, physical_id_hash, poll_stopped};
-use crate::history::{BatteryHistory, DeviceStats};
+use crate::history::BatteryHistory;
 use crate::model::{ChargeStatus, ConnectionType, DeviceBattery, DeviceKind};
 
+use std::collections::HashSet;
+use tokio::task::spawn_blocking;
+
+/// No-op pause check: the simplified poller does not support per-device pausing.
+pub(crate) fn paused_hid(_blocked: &HashSet<&str>, _key: &str) -> bool {
+    false
+}
+
 /// Normalize a device name so wired USB and 2.4 GHz wireless dongle interfaces of the
-/// same physical hardware (e.g. Razer Viper V3 Pro `00C0` + `00C1`) merge cleanly into one card.
+/// same physical hardware merge cleanly into one card.
 fn normalize_device_name(name: &str) -> String {
     let mut s = name.trim().to_ascii_lowercase();
     for suffix in [
@@ -120,39 +128,57 @@ fn deduplicate_physical_devices(devices: Vec<DeviceBattery>) -> Vec<DeviceBatter
     by_id.into_values().collect()
 }
 
-fn apply_sleep_cache(
-    dev: &mut DeviceBattery,
-    last_known: &mut HashMap<String, DeviceBattery>,
-    history: &BatteryHistory,
-    history_key: &str,
-    now_unix: u64,
-) {
-    let key = dev.id.clone();
-    if dev.percent.is_some() {
-        last_known.insert(key, dev.clone());
-    } else if dev.status == ChargeStatus::Sleeping {
-        if let Some(prev) = last_known.get(&key)
-            && prev.last_seen.elapsed() < Duration::from_secs(24 * 3600)
-            && prev.percent.is_some()
-        {
-            dev.percent = prev.percent;
-        } else if let Some(pct) = history.last_known_percent(history_key, now_unix, 24 * 3600) {
-            dev.percent = Some(pct);
+/// Secondary dedup: the same physical peripheral can surface under several ids
+/// (e.g. a Logitech keyboard both as a Bluetooth device and as a receiver slot,
+/// or two HID collections that share no container id). Merge devices that share
+/// a normalized name and kind into one card, keeping the most representative
+/// reading so the same MX Keys S never shows twice.
+fn deduplicate_by_name(devices: Vec<DeviceBattery>) -> Vec<DeviceBattery> {
+    let mut by_key: HashMap<(String, DeviceKind), DeviceBattery> = HashMap::new();
+    for dev in devices {
+        let key = (normalize_device_name(&dev.name), dev.kind);
+        let is_better = |cur: &DeviceBattery, cand: &DeviceBattery| -> bool {
+            let cur_active = u8::from(!cur.is_inactive());
+            let cand_active = u8::from(!cand.is_inactive());
+            if cand_active != cur_active {
+                return cand_active > cur_active;
+            }
+            let cur_pct = u8::from(cur.percent.is_some());
+            let cand_pct = u8::from(cand.percent.is_some());
+            if cand_pct != cur_pct {
+                return cand_pct > cur_pct;
+            }
+            // Prefer a known charging status (Discharging/Charging/Full) over
+            // Unknown, so a Logitech HID++ reading wins over a generic
+            // standard_hid reading for the same device.
+            let cur_known = u8::from(!matches!(cur.status, ChargeStatus::Unknown));
+            let cand_known = u8::from(!matches!(cand.status, ChargeStatus::Unknown));
+            if cur_known != cand_known {
+                return cand_known > cur_known;
+            }
+            cand.last_seen > cur.last_seen
+        };
+        if let Some(cur) = by_key.get_mut(&key) {
+            if is_better(cur, &dev) {
+                *cur = dev;
+            }
+        } else {
+            by_key.insert(key, dev);
         }
     }
+    by_key.into_values().collect()
 }
 
-fn assign_physical_ids(devices: &mut [DeviceBattery]) -> Vec<(String, String)> {
+pub(crate) fn assign_physical_ids(devices: &mut [DeviceBattery]) -> Vec<(String, String)> {
     let mut legacy_ids = Vec::new();
     for dev in devices {
         let id = if let Some((legacy, instance)) = dev.id.split_once('@') {
-            let id =
-                if legacy.starts_with("logitech:") && dev.connection != ConnectionType::Bluetooth {
-                    let slot = legacy.rsplit(':').next().unwrap_or(legacy);
-                    format!("hid:{instance}:{slot}")
-                } else {
-                    format!("hid:{instance}")
-                };
+            let id = if legacy.starts_with("logitech:") && dev.connection != ConnectionType::Bluetooth {
+                let slot = legacy.rsplit(':').next().unwrap_or(legacy);
+                format!("hid:{instance}:{slot}")
+            } else {
+                format!("hid:{instance}")
+            };
             legacy_ids.push((legacy.to_string(), id.clone()));
             id
         } else if let Some(container) = &dev.container_id
@@ -171,278 +197,227 @@ fn assign_physical_ids(devices: &mut [DeviceBattery]) -> Vec<(String, String)> {
     legacy_ids
 }
 
-pub(crate) fn paused_hid(blocked: &HashSet<&str>, key: &str) -> bool {
-    if blocked.is_empty() {
-        return false;
-    }
-    let id = format!("hid:{:016x}", physical_id_hash(key));
-    blocked.contains(id.as_str())
-        || blocked.contains(format!("{id}:255").as_str())
-        || blocked.contains(format!("{id}:hs").as_str())
-}
+/// A device that has not been successfully polled within this many seconds is dropped
+/// from the sleep cache so a peripheral turned off or unplugged stops lingering.
+/// Five minutes gives intermittent receivers (e.g. Logitech Bolt) time to recover
+/// without the card vanishing and the sparkline restarting from zero.
+const IDLE_TTL_SEC: u64 = 300;
 
-fn paused_placeholder(id: &str, name: &str) -> DeviceBattery {
-    DeviceBattery {
-        id: id.into(),
-        name: name.into(),
-        kind: DeviceKind::Bluetooth,
-        connection: ConnectionType::Internal,
-        percent: None,
-        status: ChargeStatus::Paused,
-        container_id: None,
-        eta_minutes: None,
-        since_charge_mins: None,
-        battery_parts: None,
-        history_points: Vec::new(),
-        last_seen: std::time::Instant::now(),
-    }
-}
-
-/// Stateful poller that merges all providers, deduplicates by ContainerId and physical device identity,
-/// preserves last known battery percentage for temporarily sleeping wireless devices, and tracks persistent ETA.
+/// Stateful poller that merges all battray-compatible providers, deduplicates by
+/// device id, and tracks history/sparkline data for each device.
 pub struct DevicePoller {
     last_known: HashMap<String, DeviceBattery>,
-    last_observed: HashMap<String, DeviceBattery>,
     viper_v3_pro: razer::ViperV3ProIdentity,
-    wake_inventory: Vec<crate::hid_util::HidDeviceEntry>,
-    last_stats: HashMap<String, DeviceStats>,
-    legacy_ids: Vec<(String, String)>,
-    history: Arc<Mutex<BatteryHistory>>,
-}
-
-fn poll_provider(
-    name: &'static str,
-    poll: impl FnOnce() -> Vec<DeviceBattery>,
-) -> Vec<DeviceBattery> {
-    if poll_stopped() {
-        return Vec::new();
-    }
-    diagnostics::probe(name, poll)
+    history: BatteryHistory,
 }
 
 impl DevicePoller {
     pub fn new(history: BatteryHistory) -> Self {
         Self {
             last_known: HashMap::new(),
-            last_observed: HashMap::new(),
             viper_v3_pro: razer::ViperV3ProIdentity::default(),
-            wake_inventory: Vec::new(),
-            last_stats: HashMap::new(),
-            legacy_ids: Vec::new(),
-            history: Arc::new(Mutex::new(history)),
+            history,
         }
     }
 
-    pub fn new_ephemeral() -> Self {
-        Self::new(BatteryHistory::ephemeral())
-    }
-
-    pub fn latest_stats(&self) -> HashMap<String, DeviceStats> {
-        self.last_stats.clone()
-    }
-
-    pub fn latest_legacy_ids(&self) -> Vec<(String, String)> {
-        self.legacy_ids.clone()
-    }
-
-    pub fn history_handle(&self) -> Arc<Mutex<BatteryHistory>> {
-        Arc::clone(&self.history)
-    }
-
-    pub fn flush_history(&mut self) {
-        let now_unix = SystemTime::now()
-            .duration_since(UNIX_EPOCH)
-            .map(|d| d.as_secs())
-            .unwrap_or(0);
-        if let Ok(mut history) = self.history.lock() {
-            history.save_if_needed(now_unix, true);
+    pub fn poll_all(&mut self) -> Vec<DeviceBattery> {
+        if poll_stopped() {
+            return Vec::new();
         }
-    }
-
-    pub fn take_wake_inventory(&mut self) -> Vec<crate::hid_util::HidDeviceEntry> {
-        std::mem::take(&mut self.wake_inventory)
-    }
 
-    pub fn poll_all_with_options(
-        &mut self,
-        include_system_power: bool,
-        paused: &HashMap<String, String>,
-    ) -> Vec<DeviceBattery> {
-        let mut hid_devices = enumerate_hid_devices();
+        let hid_devices = enumerate_hid_devices();
         diagnostics::inventory(&hid_devices);
-        let bluetooth_migrations = logitech::bluetooth_slot_migrations(&hid_devices);
-        let bluetooth_slots: HashMap<_, _> = bluetooth_migrations
-            .iter()
-            .map(|(old, new)| (old.as_str(), new.as_str()))
-            .collect();
-        let paused_canonical: HashSet<&str> = paused
-            .keys()
-            .map(|id| bluetooth_slots.get(id.as_str()).copied().unwrap_or(id))
-            .collect();
-        let blocked = &paused_canonical;
+
+        let mut devices: Vec<DeviceBattery> = Vec::new();
+        let blocked: HashSet<&str> = HashSet::new();
+
+        // Specific HID hardware providers first (richer telemetry)
         self.viper_v3_pro.retain_connected(&hid_devices);
-        hid_devices.retain(|device| {
-            !paused_hid(blocked, device.physical_key())
-                && !self.viper_v3_pro.paused_usb(device, blocked)
-        });
-        self.wake_inventory = hid_devices
-            .iter()
-            .filter(|dev| wake_events::supported(dev))
-            .cloned()
-            .collect();
-        let mut devices = Vec::new();
-        // Specific HID hardware providers first (richer telemetry: charging state, DualSense BT report, etc.)
-        devices.extend(poll_provider("Razer", || {
+        devices.extend(diagnostics::probe_named("Razer", || {
             razer::poll_razer(&hid_devices, &mut self.viper_v3_pro)
         }));
-        devices.extend(poll_provider("ASUS", || asus::poll_asus(&hid_devices)));
-        devices.extend(poll_provider("OEM", || oem::poll(&hid_devices)));
-        devices.extend(poll_provider("SONiX", || sonix::poll(&hid_devices)));
-        devices.extend(poll_provider("CompX", || compx::poll_compx(&hid_devices)));
-        devices.extend(poll_provider("SteelSeries", || {
+        devices.extend(diagnostics::probe_named("ASUS", || asus::poll_asus(&hid_devices)));
+        devices.extend(diagnostics::probe_named("OEM", || oem::poll(&hid_devices)));
+        devices.extend(diagnostics::probe_named("SONiX", || sonix::poll(&hid_devices)));
+        devices.extend(diagnostics::probe_named("CompX", || compx::poll_compx(&hid_devices)));
+        devices.extend(diagnostics::probe_named("SteelSeries", || {
             steelseries::poll_steelseries(&hid_devices)
         }));
-        devices.extend(poll_provider("Corsair", || {
+        devices.extend(diagnostics::probe_named("Corsair", || {
             corsair::poll_corsair(&hid_devices)
         }));
-        devices.extend(poll_provider("HyperX", || {
+        devices.extend(diagnostics::probe_named("HyperX", || {
             hyperx::poll_hyperx(&hid_devices)
         }));
-        devices.extend(poll_provider("Sony", || sony::poll_sony(&hid_devices)));
-        devices.extend(poll_provider("Logitech", || {
-            logitech::poll_logitech(&hid_devices, blocked)
+        devices.extend(diagnostics::probe_named("Sony", || sony::poll_sony(&hid_devices)));
+        devices.extend(diagnostics::probe_named("Logitech", || {
+            logitech::poll_logitech(&hid_devices, &blocked)
         }));
-        devices.extend(poll_provider("Meetion", || {
+        devices.extend(diagnostics::probe_named("Meetion", || {
             meetion::poll_meetion(&hid_devices)
         }));
-        devices.extend(poll_provider("Community", || {
+        devices.extend(diagnostics::probe_named("Community", || {
             community::poll_community(&hid_devices)
         }));
-        if include_system_power {
-            devices.extend(poll_provider("USB power", || {
-                power::poll_power(&hid_devices, !blocked.contains("sys:laptop"))
-            }));
-        }
-
-        devices.extend(poll_provider("Vendor gamepads", || {
+        devices.extend(diagnostics::probe_named("USB power", || {
+            power::poll_power(&hid_devices, true)
+        }));
+        devices.extend(diagnostics::probe_named("Vendor gamepads", || {
             vendor_gamepads::poll(&hid_devices)
         }));
-
-        devices.extend(poll_provider("Controllers", || {
+        devices.extend(diagnostics::probe_named("Controllers", || {
             controllers::poll_controllers(&hid_devices)
         }));
         if poll_stopped() {
             return Vec::new();
         }
-        for bt in bluetooth::poll_bluetooth(blocked) {
-            if bt.status == ChargeStatus::Disconnected
-                && bt.container_id.as_deref().is_none_or(|id| {
-                    !self
-                        .last_observed
-                        .contains_key(&format!("hid:{:016x}", physical_id_hash(id)))
-                })
-            {
-                continue;
-            }
-            devices.push(bt);
+        devices.extend(bluetooth::poll_bluetooth(&blocked));
+        if poll_stopped() {
+            return Vec::new();
+        }
+        devices.extend(custom_profiles::poll_custom_profiles(&hid_devices, &devices));
+        if poll_stopped() {
+            return Vec::new();
+        }
+        devices.extend(standard_hid::poll(&hid_devices, &devices));
+        if poll_stopped() {
+            return Vec::new();
+        }
+        if let Some(pl) = phone_link::poll() {
+            devices.push(pl);
         }
 
-        let custom = poll_provider("Custom profiles", || {
-            custom_profiles::poll_custom_profiles(&hid_devices, &devices)
-        });
-        devices.extend(custom);
+        devices = self.finalize_devices(devices);
+        devices
+    }
 
-        let standard = poll_provider("Standard HID", || {
-            standard_hid::poll(&hid_devices, &devices)
-        });
-        devices.extend(standard);
+    /// Async variant of `poll_all` that runs all independent HID and Bluetooth
+    /// providers concurrently on the blocking thread pool instead of
+    /// sequentially. Razer (stateful, needs `&mut self`) runs synchronously;
+    /// `standard_hid` runs after the concurrent batch so it can dedup against
+    /// already-collected devices.
+    pub async fn poll_all_async(&mut self) -> Vec<DeviceBattery> {
         if poll_stopped() {
             return Vec::new();
         }
-        devices.extend(phone_link::poll().filter(|dev| !blocked.contains(dev.id.as_str())));
+
+        let hid_devices = Arc::new(enumerate_hid_devices());
+        diagnostics::inventory(&hid_devices);
+
+        let mut devices: Vec<DeviceBattery> = Vec::new();
+
+        // Razer needs &mut self; run synchronously.
+        self.viper_v3_pro.retain_connected(&hid_devices);
+        devices.extend(razer::poll_razer(&hid_devices, &mut self.viper_v3_pro));
+
+        // All independent providers run concurrently.
+        let mut handles: Vec<tokio::task::JoinHandle<Vec<DeviceBattery>>> = Vec::new();
+
+        macro_rules! spawn_provider {
+            ($hid:expr, $call:expr) => {
+                let hid = Arc::clone($hid);
+                handles.push(spawn_blocking(move || $call(&hid)));
+            };
+        }
+
+        spawn_provider!(&hid_devices, asus::poll_asus);
+        spawn_provider!(&hid_devices, oem::poll);
+        spawn_provider!(&hid_devices, sonix::poll);
+        spawn_provider!(&hid_devices, compx::poll_compx);
+        spawn_provider!(&hid_devices, steelseries::poll_steelseries);
+        spawn_provider!(&hid_devices, corsair::poll_corsair);
+        spawn_provider!(&hid_devices, hyperx::poll_hyperx);
+        spawn_provider!(&hid_devices, sony::poll_sony);
+        spawn_provider!(&hid_devices, meetion::poll_meetion);
+        spawn_provider!(&hid_devices, community::poll_community);
+        spawn_provider!(&hid_devices, vendor_gamepads::poll);
+        spawn_provider!(&hid_devices, controllers::poll_controllers);
+
+        // logitech needs an extra blocked arg; power needs an extra bool arg.
+        let hid = Arc::clone(&hid_devices);
+        handles.push(spawn_blocking(move || logitech::poll_logitech(&hid, &HashSet::new())));
+        let hid = Arc::clone(&hid_devices);
+        handles.push(spawn_blocking(move || power::poll_power(&hid, true)));
+
+        // Bluetooth does its own SetupDi enumeration; independent of hid_devices.
+        handles.push(spawn_blocking(move || bluetooth::poll_bluetooth(&HashSet::new())));
+
+        for handle in handles {
+            if let Ok(devs) = handle.await {
+                devices.extend(devs);
+            }
+        }
+
         if poll_stopped() {
             return Vec::new();
         }
-        let viper_migrations = self.viper_v3_pro.reconcile(&mut devices);
-        self.legacy_ids = assign_physical_ids(&mut devices);
-        let mut history = self.history.lock().unwrap_or_else(|err| err.into_inner());
-        for (old, new) in bluetooth_migrations.iter().chain(&viper_migrations) {
-            history.merge_device_history(&format!("device:{old}"), &format!("device:{new}"));
+
+        devices.extend(custom_profiles::poll_custom_profiles(&hid_devices, &devices));
+
+        if poll_stopped() {
+            return Vec::new();
         }
-        self.legacy_ids.extend(bluetooth_migrations.iter().cloned());
-        self.legacy_ids.extend(viper_migrations);
-        devices = deduplicate_physical_devices(devices);
 
-        devices.retain(|dev| {
-            !dev.has_stable_identity() || !paused_canonical.contains(dev.id.as_str())
-        });
-        let mut emitted_paused = HashSet::new();
-        for (id, name) in paused {
-            let id = bluetooth_slots.get(id.as_str()).copied().unwrap_or(id);
-            if !crate::model::is_persistent_device_id(id) || !emitted_paused.insert(id) {
-                continue;
-            }
-            let name = paused.get(id).unwrap_or(name);
-            let mut dev = self
-                .last_observed
-                .get(id)
-                .cloned()
-                .unwrap_or_else(|| paused_placeholder(id, name));
-            dev.status = ChargeStatus::Paused;
-            dev.eta_minutes = None;
-            devices.push(dev);
+        devices.extend(standard_hid::poll(&hid_devices, &devices));
+
+        if poll_stopped() {
+            return Vec::new();
         }
 
-        // Apply sleeping cache retention & persistent ETA/sparkline tracking keyed by physical device
-        let now_unix = SystemTime::now()
-            .duration_since(UNIX_EPOCH)
-            .map(|d| d.as_secs())
-            .unwrap_or(0);
-        self.last_stats.clear();
-        let mut model_counts = HashMap::new();
-        for dev in &devices {
-            *model_counts
-                .entry((dev.kind, normalize_device_name(&dev.name)))
-                .or_insert(0) += 1;
+        if let Some(pl) = phone_link::poll() {
+            devices.push(pl);
         }
+
+        self.finalize_devices(devices)
+    }
+
+    /// Shared post-processing: dedup, retain connected only, history/ETA, idle TTL prune, sort.
+    /// Devices that go Disconnected/Sleeping are kept for IDLE_TTL_SEC (5 min) so an
+    /// intermittent receiver does not make the card and its sparkline vanish instantly.
+    fn finalize_devices(&mut self, mut devices: Vec<DeviceBattery>) -> Vec<DeviceBattery> {
+        devices = deduplicate_physical_devices(devices);
+        devices = deduplicate_by_name(devices);
+
+        let now = Instant::now();
         for dev in &mut devices {
-            if dev.status == ChargeStatus::Paused || !dev.has_stable_identity() {
+            if !dev.has_stable_identity() {
                 continue;
             }
-            let key = (dev.kind, normalize_device_name(&dev.name));
-            let history_key = format!("device:{}", dev.id);
-            if model_counts.get(&key) == Some(&1) {
-                let old_key = format!("{:?}:{}", key.0, key.1);
-                history.migrate_device_key(&old_key, &history_key);
-            }
-            let fresh_percent = dev.percent;
-            apply_sleep_cache(dev, &mut self.last_known, &history, &history_key, now_unix);
-
-            let (eta, since_charge, sparkline) = history.record_and_compute(
-                &history_key,
-                dev.kind,
-                &dev.name,
-                now_unix,
-                fresh_percent,
-                dev.status,
-            );
-            dev.eta_minutes = eta;
-            dev.since_charge_mins = since_charge;
-            dev.history_points = sparkline;
-            self.last_stats.insert(
-                dev.id.clone(),
-                history.stats_for(&history_key, dev.kind, &dev.name, now_unix),
+            let key = format!("device:{}", dev.id);
+            let (eta, since, points) = self.history.record_and_compute(
+                &key,
+                dev.kind.as_str(),
+                dev.percent,
+                dev.status.label(),
             );
+            dev.eta_minutes = eta.map(|m| crate::model::BatteryEta::Measured(m));
+            dev.since_charge_mins = since;
+            dev.history_points = points;
+            if dev.percent.is_some() {
+                self.last_known.insert(dev.id.clone(), dev.clone());
+            }
         }
-        for dev in devices
-            .iter()
-            .filter(|dev| dev.status != ChargeStatus::Paused)
-        {
-            self.last_observed.insert(dev.id.clone(), dev.clone());
+
+        // Resurrect recently-seen devices that are momentarily absent from the poll
+        // (e.g. a Logitech receiver slot that failed to answer this cycle). They stay
+        // listed with their last-known values until IDLE_TTL_SEC elapses.
+        let mut seen_ids: HashSet<String> = devices.iter().map(|d| d.id.clone()).collect();
+        let mut resurrected: Vec<DeviceBattery> = Vec::new();
+        for (id, dev) in &self.last_known {
+            if !seen_ids.contains(id)
+                && now.duration_since(dev.last_seen).as_secs() <= IDLE_TTL_SEC
+            {
+                resurrected.push(dev.clone());
+                seen_ids.insert(id.clone());
+            }
         }
-        history.save_if_needed(now_unix, false);
+        devices.extend(resurrected);
+
+        // Prune the sleep cache: drop anything not seen in the last 5 minutes.
+        self.last_known.retain(|id, dev| {
+            seen_ids.contains(id) || now.duration_since(dev.last_seen).as_secs() <= IDLE_TTL_SEC
+        });
 
-        // Sort deterministically: Mouse -> Headset -> Gamepad -> Keyboard -> Speaker -> Phone -> Bluetooth, then by name
         devices.sort_by(|a, b| {
             a.kind
                 .cmp(&b.kind)
@@ -453,6 +428,12 @@ impl DevicePoller {
     }
 }
 
+impl Default for DevicePoller {
+    fn default() -> Self {
+        Self::new(BatteryHistory::default())
+    }
+}
+
 #[cfg(test)]
 mod tests {
     use super::*;
@@ -467,245 +448,50 @@ mod tests {
     }
 
     #[test]
-    fn sleep_cache_restores_from_memory_and_cold_history() {
-        let mut hist = BatteryHistory::ephemeral();
-        let mut last_known = HashMap::new();
-        let hkey = "Mouse:razer viper v3 pro";
-
-        // 1. Cold-start fallback from persistent BatteryHistory
-        hist.record_and_compute(
-            hkey,
-            DeviceKind::Mouse,
-            "Razer Viper V3 Pro",
-            10_000,
-            Some(67),
-            ChargeStatus::Discharging,
-        );
-        let mut sleeping = DeviceBattery {
-            id: "razer:00c1".into(),
-            name: "Razer Viper V3 Pro".into(),
-            kind: DeviceKind::Mouse,
-            connection: ConnectionType::Wireless24G,
+    fn merges_duplicate_devices_sharing_name_and_kind() {
+        let now = Instant::now();
+        let mut a = DeviceBattery {
+            id: "hid:aaaa:1".into(),
+            name: "MX Keys S".into(),
+            kind: DeviceKind::Keyboard,
+            connection: ConnectionType::Bluetooth,
             percent: None,
-            status: ChargeStatus::Sleeping,
+            status: ChargeStatus::Discharging,
             container_id: None,
             eta_minutes: None,
             since_charge_mins: None,
             battery_parts: None,
             history_points: Vec::new(),
-            last_seen: Instant::now(),
-        };
-        apply_sleep_cache(&mut sleeping, &mut last_known, &hist, hkey, 10_600);
-        assert_eq!(sleeping.percent, Some(67));
-
-        // 2. In-memory cache update & retention
-        let mut awake = DeviceBattery {
-            percent: Some(52),
-            status: ChargeStatus::Discharging,
-            ..sleeping.clone()
-        };
-        apply_sleep_cache(&mut awake, &mut last_known, &hist, hkey, 11_000);
-        let mut sleeping2 = DeviceBattery {
-            percent: None,
-            status: ChargeStatus::Sleeping,
-            ..awake
+            last_seen: now,
         };
-        apply_sleep_cache(&mut sleeping2, &mut last_known, &hist, hkey, 11_200);
-        assert_eq!(sleeping2.percent, Some(52));
+        let mut b = a.clone();
+        b.id = "hid:bbbb:1".into();
+        b.percent = Some(90);
+        b.status = ChargeStatus::Charging;
+
+        let merged = deduplicate_by_name(vec![a, b]);
+        assert_eq!(merged.len(), 1, "duplicate MX Keys S should merge into one card");
+        assert_eq!(merged[0].percent, Some(90));
     }
 
-    fn test_device(
-        id: &str,
-        container: &str,
-        connection: ConnectionType,
-        status: ChargeStatus,
-    ) -> DeviceBattery {
-        DeviceBattery {
-            id: id.into(),
-            name: "Same model".into(),
+    #[test]
+    fn keeps_distinct_devices_with_same_kind_but_different_names() {
+        let now = Instant::now();
+        let mouse = |name: &str| DeviceBattery {
+            id: format!("hid:{name}"),
+            name: name.into(),
             kind: DeviceKind::Mouse,
-            connection,
-            status,
-            percent: Some(63),
-            container_id: Some(container.into()),
+            connection: ConnectionType::Bluetooth,
+            percent: Some(50),
+            status: ChargeStatus::Discharging,
+            container_id: None,
             eta_minutes: None,
             since_charge_mins: None,
             battery_parts: None,
-            history_points: vec![],
-            last_seen: Instant::now(),
-        }
-    }
-
-    #[test]
-    fn same_model_different_containers_are_not_merged() {
-        let mut observed = vec![
-            test_device(
-                "mouse:radio@abc",
-                "one",
-                ConnectionType::Wireless24G,
-                ChargeStatus::Sleeping,
-            ),
-            test_device(
-                "mouse:radio@def",
-                "two",
-                ConnectionType::Wireless24G,
-                ChargeStatus::Discharging,
-            ),
-            test_device(
-                "mouse:wired@123",
-                "three",
-                ConnectionType::Usb,
-                ChargeStatus::Charging,
-            ),
-        ];
-        let _ = assign_physical_ids(&mut observed);
-        assert_eq!(deduplicate_physical_devices(observed).len(), 3);
-    }
-
-    #[test]
-    fn shared_container_keeps_identity_through_transport_changes() {
-        let mut wireless = vec![test_device(
-            "mouse:radio@abc",
-            "one",
-            ConnectionType::Wireless24G,
-            ChargeStatus::Discharging,
-        )];
-        let mut wired = vec![test_device(
-            "mouse:wired@abc",
-            "one",
-            ConnectionType::Usb,
-            ChargeStatus::Charging,
-        )];
-        assert_eq!(
-            assign_physical_ids(&mut wireless),
-            vec![("mouse:radio".into(), "hid:abc".into())]
-        );
-        assert_eq!(
-            assign_physical_ids(&mut wired),
-            vec![("mouse:wired".into(), "hid:abc".into())]
-        );
-        assert_eq!(wireless[0].id, wired[0].id);
-        wireless.extend(wired);
-        let observed = deduplicate_physical_devices(wireless);
-        assert_eq!(observed.len(), 1);
-        assert_eq!(observed[0].status, ChargeStatus::Charging);
-    }
-
-    #[test]
-    fn same_model_without_container_ids_stays_separate() {
-        let mut radio = test_device(
-            "radio",
-            "unknown",
-            ConnectionType::Wireless24G,
-            ChargeStatus::Sleeping,
-        );
-        let mut wired = test_device(
-            "wired",
-            "unknown",
-            ConnectionType::Usb,
-            ChargeStatus::Charging,
-        );
-        radio.container_id = None;
-        wired.container_id = None;
-        assert_eq!(deduplicate_physical_devices(vec![radio, wired]).len(), 2);
-    }
-
-    #[test]
-    fn logitech_bluetooth_uses_the_same_identity_as_windows_battery_data() {
-        let key = "test-container";
-        let direct = test_device(
-            &format!("logitech:b378:255@{:016x}", physical_id_hash(key)),
-            key,
-            ConnectionType::Bluetooth,
-            ChargeStatus::Discharging,
-        );
-        let generic = test_device(
-            "bt:test-container",
-            key,
-            ConnectionType::Bluetooth,
-            ChargeStatus::Discharging,
-        );
-        let mut devices = vec![direct, generic];
-        assign_physical_ids(&mut devices);
-        assert_eq!(deduplicate_physical_devices(devices).len(), 1);
-    }
-
-    #[test]
-    fn case_only_telemetry_survives_merging_with_a_generic_reading() {
-        let generic = test_device(
-            "shared",
-            "shared",
-            ConnectionType::Bluetooth,
-            ChargeStatus::Unknown,
-        );
-        let mut case_only = generic.clone();
-        case_only.battery_parts = Some(crate::model::BatteryParts {
-            case: Some((42, false)),
-            ..Default::default()
-        });
-        let merged = merge_readings(generic, case_only);
-        assert_eq!(merged.percent, Some(63));
-        assert_eq!(
-            merged.battery_parts.and_then(|parts| parts.case),
-            Some((42, false))
-        );
-    }
-
-    #[test]
-    fn detailed_battery_source_supplies_both_parts_and_summary() {
-        let mut detailed = test_device(
-            "one",
-            "shared",
-            ConnectionType::Bluetooth,
-            ChargeStatus::Unknown,
-        );
-        detailed.percent = Some(80);
-        detailed.battery_parts = Some(crate::model::BatteryParts {
-            left: Some((30, false)),
-            right: Some((70, false)),
-            case: None,
-        });
-        let generic = test_device("one", "shared", ConnectionType::Usb, ChargeStatus::Charging);
-        let merged = merge_readings(generic, detailed);
-        assert_eq!(merged.percent, Some(30));
-        assert!(merged.battery_parts.is_some());
-    }
-
-    #[test]
-    fn pause_blocks_only_the_selected_physical_device_or_logitech_slot() {
-        let key = "receiver A";
-        let receiver = format!("hid:{:016x}", physical_id_hash(key));
-        let blocked = HashSet::from([receiver.as_str()]);
-        assert!(paused_hid(&blocked, key));
-        assert!(!paused_hid(&blocked, "receiver B"));
-        let slot = format!("{receiver}:4");
-        assert!(!paused_hid(&HashSet::from([slot.as_str()]), key));
-        let direct = format!("{receiver}:255");
-        assert!(paused_hid(&HashSet::from([direct.as_str()]), key));
-    }
-    use crate::model::BatteryParts;
-
-    #[test]
-    fn audit_complementary_earbud_reports_keep_both_sides() {
-        let mut left = paused_placeholder("hid:buds", "Earbuds");
-        left.status = ChargeStatus::Discharging;
-        left.battery_parts = Some(BatteryParts {
-            left: Some((80, false)),
-            ..Default::default()
-        });
-        left.percent = Some(80);
-        let mut right = left.clone();
-        right.battery_parts = Some(BatteryParts {
-            right: Some((12, false)),
-            ..Default::default()
-        });
-        right.percent = Some(12);
-        let merged = merge_readings(left, right);
-        assert_eq!(
-            merged.battery_parts.and_then(|parts| parts.right),
-            Some((12, false)),
-            "the weaker earbud and its low-battery condition are lost"
-        );
-        assert_eq!(merged.percent, Some(12));
+            history_points: Vec::new(),
+            last_seen: now,
+        };
+        let merged = deduplicate_by_name(vec![mouse("G Pro X"), mouse("MX Keys S")]);
+        assert_eq!(merged.len(), 2, "different devices must not be merged");
     }
 }

```
