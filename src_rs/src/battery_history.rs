use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const BASELINE_DRAIN: f64 = 8.0; // percent per hour
const MAX_AGE_SECS: i64 = 7 * 86400; // 7 days retention
const SPARKLEN: usize = 12;

/// While a device is reporting a stable percent, a sample is still recorded at
/// least this often. Exported so the chart can derive its outage-gap threshold
/// from the same value the persistence layer uses.
pub const SAMPLE_HEARTBEAT_SECS: i64 = 900;

#[derive(Clone, Default, Serialize, Deserialize)]
struct HistoryEntry {
    samples: Vec<(i64, u8)>,
    drain_rate: Option<f64>,
    last_charged: i64,
    charging_session: bool,
}

impl HistoryEntry {
    fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
    }

    fn record(
        &mut self,
        _kind: &str,
        percent: u8,
        status: &str,
    ) -> (Option<u32>, Option<u32>, Vec<u8>) {
        let now = Self::now();

        // Prune old samples (> 7 days)
        let cutoff = now - MAX_AGE_SECS;
        self.samples.retain(|(t, _)| *t >= cutoff);

        // Track charging state
        let was_charging = self.charging_session;
        let is_charging = status == "Charging" || status == "Full";
        if is_charging && !was_charging {
            self.last_charged = now;
            self.charging_session = true;
        } else if status == "Discharging" && was_charging {
            self.charging_session = false;
        }

        // Push sample if meaningful
        let should_push = self.samples.is_empty()
            || self.samples.last().map_or(true, |(_, p)| *p != percent)
            || now - self.samples.last().unwrap().0 >= SAMPLE_HEARTBEAT_SECS;
        if should_push {
            self.samples.push((now, percent));
        }

        // Compute drain rate from last 10 samples
        let mut rate: Option<f64> = None;
        if status == "Discharging" && self.samples.len() >= 2 {
            let tail: &[(i64, u8)] = &self.samples[self.samples.len().min(10)..];
            let transitions: Vec<(i64, u8)> = tail
                .windows(2)
                .filter(|w| w[1].1 < w[0].1)
                .map(|w| (w[1].0, w[1].1))
                .collect();
            if !transitions.is_empty() {
                let first = transitions[0];
                let last = transitions[transitions.len() - 1];
                let elapsed = last.0 - first.0;
                let drop = first.1 as i64 - last.1 as i64;
                if elapsed >= 600 && drop >= 1 {
                    let computed = drop as f64 * 3600.0 / elapsed as f64;
                    if (0.05..=500.0).contains(&computed) {
                        let base = BASELINE_DRAIN;
                        let previous = self.drain_rate.unwrap_or(base);
                        let new_rate = (0.15 * computed + 0.85 * previous)
                            .min(base * 3.0)
                            .max(base * 0.35);
                        self.drain_rate = Some(new_rate.round() / 1000.0 * 1000.0);
                        rate = self.drain_rate;
                    }
                }
            }
        }

        let effective = rate.unwrap_or(BASELINE_DRAIN);

        // ETA
        let eta = if status == "Discharging" && percent > 0 && effective > 0.0 {
            let minutes = (percent as f64 / effective * 60.0).round() as u32;
            if (5..=30000).contains(&minutes) {
                Some(minutes)
            } else {
                None
            }
        } else if status == "Charging" && percent < 100 {
            let charge_rate = effective; // simplified: use same rate
            let minutes = ((100 - percent) as f64 / charge_rate * 60.0).round() as u32;
            if (2..=600).contains(&minutes) {
                Some(minutes)
            } else {
                None
            }
        } else {
            None
        };

        // Since charge (minutes)
        let since = if self.last_charged > 0 && now - self.last_charged >= 60 {
            Some(((now - self.last_charged) / 60) as u32)
        } else {
            None
        };

        // History points (last 12 samples)
        let points: Vec<u8> = self
            .samples
            .iter()
            .rev()
            .take(SPARKLEN)
            .rev()
            .map(|(_, p)| *p)
            .collect();

        (eta, since, points)
    }

    #[allow(dead_code)]
    fn last_known_percent(&self, now: i64, max_age: i64) -> Option<u8> {
        for (t, p) in self.samples.iter().rev() {
            let age = now - *t;
            if 0 <= age && age <= max_age {
                return Some(*p);
            }
        }
        None
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct BatteryHistory {
    entries: BTreeMap<String, HistoryEntry>,
}

impl BatteryHistory {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(&self)?)?;
        Ok(())
    }

    pub fn record_and_compute(
        &mut self,
        key: &str,
        _kind: &str,
        percent: Option<u8>,
        status: &str,
    ) -> (Option<u32>, Option<u32>, Vec<u8>) {
        let Some(pct) = percent else {
            return (None, None, Vec::new());
        };
        let entry = self.entries.entry(key.to_string()).or_default();
        entry.record(_kind, pct, status)
    }

    /// Append a single percent sample for `key` (pruned to 7 days, deduped).
    pub fn push_sample(&mut self, key: &str, percent: u8) {
        let now = HistoryEntry::now();
        let entry = self.entries.entry(key.to_string()).or_default();
        let cutoff = now - MAX_AGE_SECS;
        entry.samples.retain(|(t, _)| *t >= cutoff);
        let should_push = entry.samples.is_empty()
            || entry.samples.last().map_or(true, |(_, p)| *p != percent)
            || now - entry.samples.last().unwrap().0 >= SAMPLE_HEARTBEAT_SECS;
        if should_push {
            entry.samples.push((now, percent));
        }
    }

    pub fn samples_for(&self, key: &str) -> Option<&Vec<(i64, u8)>> {
        self.entries.get(key).map(|e| &e.samples)
    }

    #[allow(dead_code)]
    pub fn last_known_percent(&self, key: &str, now: i64, max_age: i64) -> Option<u8> {
        self.entries.get(key).and_then(|e| e.last_known_percent(now, max_age))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_discharging() {
        let mut history = BatteryHistory::default();
        let (_eta, _since, points) = history.record_and_compute("test:1", "mouse", Some(80), "Discharging");
        assert!(points.len() <= 12);
        assert!(points.contains(&80));
    }

    #[test]
    fn test_last_known_percent() {
        let mut history = BatteryHistory::default();
        let now = HistoryEntry::now();
        history.entries.insert(
            "test:1".to_string(),
            HistoryEntry {
                samples: vec![(now - 100, 50), (now, 40)],
                ..Default::default()
            },
        );
        assert_eq!(history.last_known_percent("test:1", now, 3600), Some(40));
    }

    #[test]
    fn test_push_sample_prunes_and_dedups() {
        let mut history = BatteryHistory::default();
        history.push_sample("k", 50);
        history.push_sample("k", 50); // dup, ignored
        history.push_sample("k", 55);
        let samples = history.samples_for("k").unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0].1, 50);
        assert_eq!(samples[1].1, 55);
    }

    #[test]
    fn test_load_save_roundtrip() {
        let path = std::env::temp_dir().join("pyrodock_battery_history_test.json");
        let _ = std::fs::remove_file(&path);
        let mut history = BatteryHistory::default();
        history.push_sample("mouse", 80);
        history.save(&path).unwrap();
        let loaded = BatteryHistory::load(&path);
        let samples = loaded.samples_for("mouse").unwrap();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0].1, 80);
        let _ = std::fs::remove_file(&path);
    }
}
