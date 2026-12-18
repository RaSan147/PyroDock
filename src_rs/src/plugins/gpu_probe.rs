//! One reading shape for every vendor library.
//!
//! DXGI supplies the adapter list. Each probe fills temperature and VRAM for the
//! adapter it recognizes. The monitor loop never names a vendor.

#[derive(Clone, Debug)]
pub struct ProbeReading {
    pub name: String,
    pub location: Option<(u32, u32, u32)>,
    pub temperature_c: Option<u32>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub usage_percent: Option<u32>,
}

pub trait GpuProbe {
    fn sample(&mut self) -> Vec<ProbeReading>;
}

pub fn find_reading<'a>(
    readings: &'a [ProbeReading],
    name: &str,
    bus: u32,
    device: u32,
    function: u32,
) -> Option<&'a ProbeReading> {
    readings
        .iter()
        .find(|gpu| gpu.location == Some((bus, device, function)))
        .or_else(|| {
            readings.iter().find(|gpu| {
                matches!(gpu.location, Some((probe_bus, probe_device, _)) if probe_bus == bus && probe_device == device)
            })
        })
        .or_else(|| {
            let name = name.to_ascii_lowercase();
            readings.iter().find(|gpu| {
                let probe = gpu.name.to_ascii_lowercase();
                !name.is_empty()
                    && !probe.is_empty()
                    && (name.contains(&probe) || probe.contains(&name))
            })
        })
}

/// A probe fills a hole left by the Windows counters. A live counter wins over a zero probe.
pub fn merge_probe(
    counter_used: u64,
    counter_total: u64,
    counter_usage: u32,
    probe: Option<&ProbeReading>,
) -> (u64, u64, u32, Option<u32>) {
    let Some(probe) = probe else {
        return (counter_used, counter_total, counter_usage, None);
    };
    let used = match probe.vram_used {
        Some(used) if used > 0 || counter_used == 0 => used,
        _ => counter_used,
    };
    let total = match probe.vram_total {
        Some(total) if total > 0 => total,
        _ => counter_total,
    };
    let usage = match probe.usage_percent {
        Some(usage) if counter_usage == 0 => usage,
        _ => counter_usage,
    };
    (used, total, usage, probe.temperature_c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(name: &str, bus: u32, device: u32, function: u32) -> ProbeReading {
        ProbeReading {
            name: name.into(),
            location: Some((bus, device, function)),
            temperature_c: Some(60),
            vram_used: None,
            vram_total: None,
            usage_percent: None,
        }
    }

    #[test]
    fn pci_location_wins_over_the_adapter_name() {
        let readings = [
            reading("AMD Radeon RX 7800 XT", 3, 0, 0),
            reading("Intel Arc A770", 8, 0, 0),
        ];
        let matched = find_reading(&readings, "AMD Radeon RX 7800 XT", 8, 0, 0).unwrap();
        assert_eq!(matched.name, "Intel Arc A770");
    }

    #[test]
    fn probe_fills_missing_vram_and_temperature() {
        let mut probe = reading("GPU", 1, 0, 0);
        probe.temperature_c = Some(62);
        probe.vram_used = Some(3 * 1024 * 1024 * 1024);
        probe.vram_total = Some(16 * 1024 * 1024 * 1024);

        let (used, total, usage, temperature) = merge_probe(0, 0, 0, Some(&probe));

        assert_eq!(used, 3 * 1024 * 1024 * 1024);
        assert_eq!(total, 16 * 1024 * 1024 * 1024);
        assert_eq!(usage, 0);
        assert_eq!(temperature, Some(62));
    }

    #[test]
    fn live_counter_wins_when_the_probe_reports_no_usage() {
        let mut probe = reading("GPU", 1, 0, 0);
        probe.temperature_c = None;
        probe.vram_used = Some(0);
        probe.vram_total = Some(8 << 30);
        probe.usage_percent = Some(4);

        let (used, total, usage, temperature) = merge_probe(512 << 20, 0, 22, Some(&probe));

        assert_eq!(used, 512 << 20);
        assert_eq!(total, 8 << 30);
        assert_eq!(usage, 22);
        assert_eq!(temperature, None);
    }
}
