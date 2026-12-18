//! System-wide GPU counters, read the same way Task Manager does.
//!
//! Adapters come from DXGI; used memory and utilization come from the
//! `GPU Adapter Memory` and `GPU Engine` performance counters, whose instance
//! names carry the adapter LUID. DXGI's `QueryVideoMemoryInfo` is not used
//! because it only reports memory used by the calling process.

use std::collections::HashMap;

use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTERADDRESS, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID,
    D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo,
    KMTQAITYPE_ADAPTERADDRESS,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

pub struct AdapterSample {
    pub name: String,
    pub bus: u32,
    pub device: u32,
    pub function: u32,
    pub vram_used: u64,
    pub vram_total: u64,
    pub usage_percent: f32,
}

pub struct Adapters {
    query: PDH_HQUERY,
    memory: PDH_HCOUNTER,
    engines: PDH_HCOUNTER,
}

impl Adapters {
    pub fn new() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != ERROR_SUCCESS.0 {
                return None;
            }
            let memory = add_counter(query, r"\GPU Adapter Memory(*)\Dedicated Usage");
            let engines = add_counter(query, r"\GPU Engine(*)\Utilization Percentage");
            let (Some(memory), Some(engines)) = (memory, engines) else {
                PdhCloseQuery(query);
                return None;
            };
            // Rate counters need a baseline before the first formatted read.
            PdhCollectQueryData(query);
            Some(Self {
                query,
                memory,
                engines,
            })
        }
    }

    pub fn sample(&mut self) -> Vec<AdapterSample> {
        let (memory, engines) = unsafe {
            PdhCollectQueryData(self.query);
            (read_counter(self.memory), read_counter(self.engines))
        };

        let mut used_by_luid: HashMap<(i32, u32), f64> = HashMap::new();
        for (name, value) in memory {
            if let Some(luid) = parse_luid(&name) {
                *used_by_luid.entry(luid).or_default() += value;
            }
        }

        // Task Manager reports the busiest engine type, not the sum of all engines.
        let mut by_engine_type: HashMap<((i32, u32), String), f64> = HashMap::new();
        for (name, value) in engines {
            if let (Some(luid), Some(kind)) = (parse_luid(&name), engine_type(&name)) {
                *by_engine_type.entry((luid, kind.to_owned())).or_default() += value;
            }
        }
        let mut usage_by_luid: HashMap<(i32, u32), f64> = HashMap::new();
        for ((luid, _), value) in by_engine_type {
            let entry = usage_by_luid.entry(luid).or_default();
            *entry = entry.max(value);
        }

        enumerate_adapters()
            .into_iter()
            .map(|adapter| {
                let key = (adapter.luid.HighPart, adapter.luid.LowPart);
                AdapterSample {
                    name: adapter.name,
                    bus: adapter.bus,
                    device: adapter.device,
                    function: adapter.function,
                    vram_used: used_by_luid.get(&key).copied().unwrap_or(0.0) as u64,
                    vram_total: adapter.vram_total,
                    usage_percent: usage_by_luid
                        .get(&key)
                        .copied()
                        .unwrap_or(0.0)
                        .clamp(0.0, 100.0) as f32,
                }
            })
            .collect()
    }
}

impl Drop for Adapters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

struct ListedAdapter {
    name: String,
    luid: LUID,
    bus: u32,
    device: u32,
    function: u32,
    vram_total: u64,
}

fn enumerate_adapters() -> Vec<ListedAdapter> {
    let mut adapters = Vec::new();
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return adapters;
    };
    let mut index = 0;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let software = desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0;
        if software {
            continue;
        }
        let Some((bus, device, function)) = pci_address(desc.AdapterLuid) else {
            continue;
        };
        let len = desc
            .Description
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(desc.Description.len());
        adapters.push(ListedAdapter {
            name: String::from_utf16_lossy(&desc.Description[..len]),
            luid: desc.AdapterLuid,
            bus,
            device,
            function,
            vram_total: desc.DedicatedVideoMemory as u64,
        });
    }
    adapters
}

/// Virtual adapters (virtual displays, remote sessions) mirror a real card's
/// name and memory size but have no PCI location.
fn pci_address(luid: LUID) -> Option<(u32, u32, u32)> {
    unsafe {
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: luid,
            hAdapter: 0,
        };
        if D3DKMTOpenAdapterFromLuid(&mut open).is_err() {
            return None;
        }
        let mut address = D3DKMT_ADAPTERADDRESS::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERADDRESS,
            pPrivateDriverData: &mut address as *mut _ as _,
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTERADDRESS>() as u32,
        };
        let queried = D3DKMTQueryAdapterInfo(&mut query).is_ok();
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
        (queried && address.BusNumber != u32::MAX).then_some((
            address.BusNumber,
            address.DeviceNumber,
            address.FunctionNumber,
        ))
    }
}

unsafe fn add_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let path = HSTRING::from(path);
    let mut counter = PDH_HCOUNTER::default();
    let status = unsafe { PdhAddEnglishCounterW(query, &path, 0, &mut counter) };
    (status == ERROR_SUCCESS.0 && !counter.is_invalid()).then_some(counter)
}

unsafe fn read_counter(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let mut buffer_size = 0u32;
    let mut item_count = 0u32;
    unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            None,
        );
        if buffer_size == 0 || item_count == 0 {
            return Vec::new();
        }
        // u64 storage keeps the item array correctly aligned.
        let mut buffer = vec![0u64; (buffer_size as usize).div_ceil(8)];
        let items_ptr = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buffer_size,
            &mut item_count,
            Some(items_ptr),
        );
        if status != ERROR_SUCCESS.0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items_ptr, item_count as usize)
            .iter()
            .filter_map(|item| {
                let name = item.szName.to_string().ok()?;
                Some((name, item.FmtValue.Anonymous.doubleValue))
            })
            .collect()
    }
}

/// Parses `luid_0x00000000_0x0001A391_...` into `(HighPart, LowPart)`.
fn parse_luid(instance: &str) -> Option<(i32, u32)> {
    let rest = &instance[instance.find("luid_0x")? + "luid_0x".len()..];
    let mut parts = rest.split('_');
    let high = u32::from_str_radix(parts.next()?, 16).ok()?;
    let low = u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok()?;
    Some((high as i32, low))
}

/// Extracts `3D` from `pid_1234_luid_..._phys_0_eng_0_engtype_3D`.
fn engine_type(instance: &str) -> Option<&str> {
    Some(&instance[instance.find("engtype_")? + "engtype_".len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_instance_names() {
        let name = "pid_1234_luid_0x00000000_0x0001A391_phys_0_eng_0_engtype_3D";
        assert_eq!(parse_luid(name), Some((0, 0x0001_A391)));
        assert_eq!(engine_type(name), Some("3D"));
        assert_eq!(
            parse_luid("luid_0x00000000_0x000178a6_phys_0"),
            Some((0, 0x0001_78A6))
        );
    }
}
