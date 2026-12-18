//! AMD temperature and VRAM, from one ADL context in `atiadlxx.dll`.
//!
//! PMLog supplies the die temperature. `MemoryInfo2` supplies the heap size
//! and `DedicatedVRAMUsage` supplies bytes in use. NVIDIA stays on NVML.

use std::ffi::c_void;

use super::gpu_probe::{GpuProbe, ProbeReading};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, s, w};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FreeLibrary(module: HMODULE) -> i32;
}

const ADL_MAX_PATH: usize = 256;
const ADL_VENDOR_AMD: i32 = 0x1002;
const MAX_ADAPTERS: i32 = 64;
const PMLOG_SENSORS: usize = 256;

const TEMPERATURE_EDGE: usize = 8;
const TEMPERATURE_HOTSPOT: usize = 27;
const TEMPERATURE_GFX: usize = 28;
const TEMPERATURE_SOC: usize = 29;
const TEMPERATURE_ORDER: [usize; 4] = [
    TEMPERATURE_EDGE,
    TEMPERATURE_HOTSPOT,
    TEMPERATURE_GFX,
    TEMPERATURE_SOC,
];

#[repr(C)]
#[derive(Clone, Copy)]
struct AdapterInfo {
    size: i32,
    adapter_index: i32,
    udid: [u8; ADL_MAX_PATH],
    bus_number: i32,
    device_number: i32,
    function_number: i32,
    vendor_id: i32,
    adapter_name: [u8; ADL_MAX_PATH],
    display_name: [u8; ADL_MAX_PATH],
    present: i32,
    exist: i32,
    driver_path: [u8; ADL_MAX_PATH],
    driver_path_ext: [u8; ADL_MAX_PATH],
    pnp_string: [u8; ADL_MAX_PATH],
    os_display_index: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct MemoryInfo2 {
    memory_size: i64,
    memory_type: [u8; ADL_MAX_PATH],
    memory_bandwidth: i64,
    hyper_memory_size: i64,
    invisible_memory_size: i64,
    visible_memory_size: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Sensor {
    pub supported: i32,
    pub value: i32,
}

#[repr(C)]
struct PmLog {
    size: i32,
    sensors: [Sensor; PMLOG_SENSORS],
}

const _: () = assert!(size_of::<AdapterInfo>() == 1572);
const _: () = assert!(size_of::<MemoryInfo2>() == 296);
const _: () = assert!(size_of::<PmLog>() == 4 + PMLOG_SENSORS * 8);

type ControlCreate = unsafe extern "system" fn(
    unsafe extern "system" fn(i32) -> *mut c_void,
    i32,
    *mut *mut c_void,
) -> i32;
type ControlDestroy = unsafe extern "system" fn(*mut c_void) -> i32;
type AdapterCount = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
type AdapterInfoGet = unsafe extern "system" fn(*mut c_void, *mut AdapterInfo, i32) -> i32;
type PmLogGet = unsafe extern "system" fn(*mut c_void, i32, *mut PmLog) -> i32;
type VramUsageGet = unsafe extern "system" fn(*mut c_void, i32, *mut i32) -> i32;
type MemoryInfoGet = unsafe extern "system" fn(*mut c_void, i32, *mut MemoryInfo2) -> i32;

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}

/// ADL frees callback blocks with the CRT `free`, so this has to be `malloc`.
unsafe extern "system" fn adl_alloc(size: i32) -> *mut c_void {
    if size <= 0 {
        return std::ptr::null_mut();
    }
    unsafe { malloc(size as usize) }
}

pub struct AmdGpus {
    module: HMODULE,
    context: *mut c_void,
    destroy: ControlDestroy,
    adapter_count: AdapterCount,
    adapter_info: AdapterInfoGet,
    pmlog: Option<PmLogGet>,
    vram_usage: Option<VramUsageGet>,
    memory_info: Option<MemoryInfoGet>,
}

impl AmdGpus {
    pub fn open() -> Option<Self> {
        match unsafe { bind_module() } {
            Ok(gpus) => Some(gpus),
            Err(error) => {
                tracing::debug!("AMD ADL unavailable: {error}");
                None
            }
        }
    }

    fn adapters(&self) -> Vec<AdapterInfo> {
        unsafe {
            let mut count = 0i32;
            if (self.adapter_count)(self.context, &mut count) < 0
                || !(1..=MAX_ADAPTERS).contains(&count)
            {
                return Vec::new();
            }
            let mut infos = vec![
                AdapterInfo {
                    size: size_of::<AdapterInfo>() as i32,
                    ..std::mem::zeroed()
                };
                count as usize
            ];
            let bytes = size_of::<AdapterInfo>() * infos.len();
            if (self.adapter_info)(self.context, infos.as_mut_ptr(), bytes as i32) < 0 {
                return Vec::new();
            }
            let mut chosen: Vec<AdapterInfo> = Vec::new();
            for info in infos {
                if info.vendor_id != ADL_VENDOR_AMD
                    || info.exist == 0
                    || info.bus_number < 0
                    || info.device_number < 0
                    || info.function_number < 0
                {
                    continue;
                }
                let same = chosen.iter_mut().find(|kept| {
                    kept.bus_number == info.bus_number
                        && kept.device_number == info.device_number
                        && kept.function_number == info.function_number
                });
                if let Some(kept) = same {
                    if kept.present == 0 && info.present != 0 {
                        *kept = info;
                    }
                } else {
                    chosen.push(info);
                }
            }
            chosen
        }
    }

    fn temperature(&self, index: i32) -> Option<u32> {
        let pmlog = self.pmlog?;
        unsafe {
            let mut log = PmLog {
                size: size_of::<PmLog>() as i32,
                sensors: std::mem::zeroed(),
            };
            if pmlog(self.context, index, &mut log) < 0 {
                return None;
            }
            sensor_temperature(&log.sensors)
        }
    }

    fn vram_used(&self, index: i32) -> Option<u64> {
        let usage = self.vram_usage?;
        let mut megabytes = 0i32;
        if unsafe { usage(self.context, index, &mut megabytes) } < 0 || megabytes < 0 {
            return None;
        }
        Some(megabytes as u64 * 1024 * 1024)
    }

    fn vram_total(&self, index: i32) -> Option<u64> {
        let memory_info = self.memory_info?;
        unsafe {
            let mut info = std::mem::zeroed();
            if memory_info(self.context, index, &mut info) < 0 {
                return None;
            }
            vram_total_bytes(&info)
        }
    }
}

impl GpuProbe for AmdGpus {
    fn sample(&mut self) -> Vec<ProbeReading> {
        self.adapters()
            .into_iter()
            .map(|adapter| ProbeReading {
                name: c_string(&adapter.adapter_name),
                location: Some((
                    adapter.bus_number as u32,
                    adapter.device_number as u32,
                    adapter.function_number as u32,
                )),
                temperature_c: self.temperature(adapter.adapter_index),
                vram_used: self.vram_used(adapter.adapter_index),
                vram_total: self.vram_total(adapter.adapter_index),
                usage_percent: None,
            })
            .collect()
    }
}

impl Drop for AmdGpus {
    fn drop(&mut self) {
        unsafe {
            if !self.context.is_null() {
                (self.destroy)(self.context);
                self.context = std::ptr::null_mut();
            }
            let _ = FreeLibrary(self.module);
        }
    }
}

unsafe fn bind_module() -> Result<AmdGpus, String> {
    unsafe {
        let module = LoadLibraryW(w!("atiadlxx.dll")).map_err(|error| error.to_string())?;
        match bind(module) {
            Ok(gpus) => Ok(gpus),
            Err(error) => {
                let _ = FreeLibrary(module);
                Err(error)
            }
        }
    }
}

unsafe fn bind(module: HMODULE) -> Result<AmdGpus, String> {
    unsafe {
        let create = proc::<ControlCreate>(module, s!("ADL2_Main_Control_Create"))
            .ok_or("ADL2_Main_Control_Create missing")?;
        let destroy = proc::<ControlDestroy>(module, s!("ADL2_Main_Control_Destroy"))
            .ok_or("ADL2_Main_Control_Destroy missing")?;
        let adapter_count = proc::<AdapterCount>(module, s!("ADL2_Adapter_NumberOfAdapters_Get"))
            .ok_or("ADL2_Adapter_NumberOfAdapters_Get missing")?;
        let adapter_info = proc::<AdapterInfoGet>(module, s!("ADL2_Adapter_AdapterInfo_Get"))
            .ok_or("ADL2_Adapter_AdapterInfo_Get missing")?;
        let pmlog = proc::<PmLogGet>(module, s!("ADL2_New_QueryPMLogData_Get"));
        let vram_usage = proc::<VramUsageGet>(module, s!("ADL2_Adapter_DedicatedVRAMUsage_Get"));
        let memory_info = proc::<MemoryInfoGet>(module, s!("ADL2_Adapter_MemoryInfo2_Get"));
        if pmlog.is_none() && vram_usage.is_none() && memory_info.is_none() {
            return Err("ADL exports have no temperature or VRAM entry points".into());
        }
        let mut context = std::ptr::null_mut();
        let status = create(adl_alloc, 0, &mut context);
        if status < 0 || context.is_null() {
            return Err(format!("ADL2_Main_Control_Create returned {status}"));
        }
        Ok(AmdGpus {
            module,
            context,
            destroy,
            adapter_count,
            adapter_info,
            pmlog,
            vram_usage,
            memory_info,
        })
    }
}

/// `GetProcAddress` types every export as `fn() -> isize`.
unsafe fn proc<T>(module: HMODULE, name: PCSTR) -> Option<T> {
    unsafe {
        let found = GetProcAddress(module, name)?;
        Some(std::mem::transmute_copy(&found))
    }
}

pub(crate) fn sensor_temperature(sensors: &[Sensor]) -> Option<u32> {
    TEMPERATURE_ORDER.iter().find_map(|&index| {
        let sensor = sensors.get(index)?;
        (sensor.supported != 0)
            .then(|| celsius(sensor.value))
            .flatten()
    })
}

fn celsius(value: i32) -> Option<u32> {
    if value <= 0 {
        return None;
    }
    let degrees = if value > 1000 { value / 1000 } else { value };
    (1..=200).contains(&degrees).then_some(degrees as u32)
}

/// Dedicated heap, then the visible plus invisible split, then the APU shared heap.
pub(crate) fn vram_total_bytes(info: &MemoryInfo2) -> Option<u64> {
    let dedicated = if info.memory_size > 0 {
        info.memory_size as u64
    } else {
        info.visible_memory_size.max(0) as u64 + info.invisible_memory_size.max(0) as u64
    };
    let total = if dedicated > 0 {
        dedicated
    } else {
        info.hyper_memory_size.max(0) as u64
    };
    (total > 0).then_some(total)
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::gpu_probe::GpuProbe;
    use super::*;

    fn sensors(pairs: &[(usize, i32)]) -> Vec<Sensor> {
        let mut sensors = vec![
            Sensor {
                supported: 0,
                value: 0
            };
            64
        ];
        for &(index, value) in pairs {
            sensors[index] = Sensor {
                supported: 1,
                value,
            };
        }
        sensors
    }

    fn memory(size: i64, visible: i64, invisible: i64, hyper: i64) -> MemoryInfo2 {
        MemoryInfo2 {
            memory_size: size,
            memory_type: [0; ADL_MAX_PATH],
            memory_bandwidth: 0,
            hyper_memory_size: hyper,
            invisible_memory_size: invisible,
            visible_memory_size: visible,
        }
    }

    #[test]
    fn temperature_prefers_edge_then_hotspot() {
        assert_eq!(
            sensor_temperature(&sensors(&[
                (TEMPERATURE_EDGE, 61),
                (TEMPERATURE_HOTSPOT, 84)
            ])),
            Some(61)
        );
        assert_eq!(
            sensor_temperature(&sensors(&[(TEMPERATURE_HOTSPOT, 84)])),
            Some(84)
        );
        assert_eq!(
            sensor_temperature(&sensors(&[(TEMPERATURE_EDGE, 61_000)])),
            Some(61)
        );
        assert_eq!(
            sensor_temperature(&sensors(&[(TEMPERATURE_EDGE, 0), (TEMPERATURE_SOC, 55)])),
            Some(55)
        );
    }

    #[test]
    fn vram_total_uses_the_dedicated_heap_then_the_shared_heap() {
        assert_eq!(
            vram_total_bytes(&memory(16 << 30, 0, 0, 32 << 30)),
            Some(16 << 30)
        );
        assert_eq!(
            vram_total_bytes(&memory(0, 2 << 30, 6 << 30, 0)),
            Some(8 << 30)
        );
        assert_eq!(
            vram_total_bytes(&memory(0, 0, 0, 512 << 20)),
            Some(512 << 20)
        );
        assert_eq!(vram_total_bytes(&memory(0, 0, 0, 0)), None);
    }

    #[test]
    fn reads_the_installed_amd_adapter() {
        let Some(mut amd) = AmdGpus::open() else {
            return;
        };
        let readings = amd.sample();
        assert!(
            readings
                .iter()
                .any(|gpu| gpu.temperature_c.is_some() || gpu.vram_total.is_some()),
            "ADL reported no temperature or VRAM: {readings:?}"
        );
    }
}
