//! NVIDIA temperature, VRAM, and utilization from NVML.

use super::gpu_probe::{GpuProbe, ProbeReading};

pub struct NvmlProbe {
    nvml: nvml_wrapper::Nvml,
}

impl NvmlProbe {
    pub fn open() -> Option<Self> {
        nvml_wrapper::Nvml::init().ok().map(|nvml| Self { nvml })
    }
}

impl GpuProbe for NvmlProbe {
    fn sample(&mut self) -> Vec<ProbeReading> {
        let count = self.nvml.device_count().unwrap_or(0);
        (0..count)
            .filter_map(|index| {
                let device = self.nvml.device_by_index(index).ok()?;
                let pci = device.pci_info().ok();
                let memory = device.memory_info().ok();
                let util = device.utilization_rates().ok();
                let name = device.name().unwrap_or_else(|_| format!("GPU {index}"));
                let temperature_c = device
                    .temperature(nvml_wrapper::enum_wrappers::device::TemperatureSensor::Gpu)
                    .ok();
                Some(ProbeReading {
                    name,
                    location: pci
                        .as_ref()
                        .map(|info| (info.bus, info.device, pci_function(&info.bus_id))),
                    temperature_c,
                    vram_used: memory.as_ref().map(|info| info.used),
                    vram_total: memory.as_ref().map(|info| info.total),
                    usage_percent: util.map(|info| info.gpu),
                })
            })
            .collect()
    }
}

/// `00000000:01:00.0` stores the function after the dot.
fn pci_function(bus_id: &str) -> u32 {
    bus_id
        .rsplit('.')
        .next()
        .and_then(|function| function.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_function_from_the_nvml_bus_id() {
        assert_eq!(pci_function("00000000:01:00.0"), 0);
        assert_eq!(pci_function("00000000:03:00.1"), 1);
        assert_eq!(pci_function("no-dot"), 0);
    }
}
