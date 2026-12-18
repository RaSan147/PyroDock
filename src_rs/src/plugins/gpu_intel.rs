//! Intel temperature and VRAM, from one IGCL context in `ControlLib.dll`.
//!
//! `ctlTemperatureGetState` supplies the GPU sensor in Celsius.
//! `ctlMemoryGetState` supplies the on-board heap, or the shared heap on an iGPU.
//! NVIDIA stays on NVML and AMD stays on ADL.

use std::ffi::c_void;

use super::gpu_probe::{GpuProbe, ProbeReading};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, s, w};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FreeLibrary(module: HMODULE) -> i32;
}

const DEVICE_NAME_LEN: usize = 100;
const RESERVED_LEN: usize = 108;
const MAX_HANDLES: u32 = 32;
const APP_VERSION: u32 = (1 << 16) | 1;
const INIT_USE_LEVEL_ZERO: u32 = 1;
const DEVICE_TYPE_GRAPHICS: u32 = 1;
const MEM_LOC_SYSTEM: u32 = 0;
const MEM_LOC_DEVICE: u32 = 1;
const TEMP_GLOBAL: u32 = 0;
const TEMP_GPU: u32 = 1;

#[repr(C)]
struct ApplicationId {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct InitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    application_uid: ApplicationId,
}

#[repr(C)]
struct FirmwareVersion {
    major: u64,
    minor: u64,
    build: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AdapterBdf {
    bus: u8,
    device: u8,
    function: u8,
}

#[repr(C)]
struct DeviceProps {
    size: u32,
    version: u8,
    device_id: *mut c_void,
    device_id_size: u32,
    device_type: u32,
    supported_functions: u32,
    driver_version: u64,
    firmware: FirmwareVersion,
    pci_vendor_id: u32,
    pci_device_id: u32,
    rev_id: u32,
    num_eus_per_sub_slice: u32,
    num_sub_slices_per_slice: u32,
    num_slices: u32,
    name: [u8; DEVICE_NAME_LEN],
    adapter_flags: u32,
    frequency: u32,
    pci_subsys_id: u16,
    pci_subsys_vendor_id: u16,
    bdf: AdapterBdf,
    num_xe_cores: u32,
    reserved: [u8; RESERVED_LEN],
}

#[repr(C)]
struct MemProps {
    size: u32,
    version: u8,
    mem_type: u32,
    location: u32,
    physical_size: u64,
    bus_width: i32,
    num_channels: i32,
}

#[repr(C)]
struct MemState {
    size: u32,
    version: u8,
    free: u64,
    total: u64,
}

#[repr(C)]
struct TempProps {
    size: u32,
    version: u8,
    sensor_type: u32,
    max_temperature: f64,
}

const _: () = assert!(size_of::<InitArgs>() == 36);
const _: () = assert!(size_of::<DeviceProps>() == 320);
const _: () = assert!(size_of::<MemProps>() == 32);
const _: () = assert!(size_of::<MemState>() == 24);
const _: () = assert!(size_of::<TempProps>() == 24);

type CtlInit = unsafe extern "C" fn(*mut InitArgs, *mut *mut c_void) -> u32;
type CtlClose = unsafe extern "C" fn(*mut c_void) -> u32;
type CtlEnum = unsafe extern "C" fn(*mut c_void, *mut u32, *mut *mut c_void) -> u32;
type CtlDeviceProps = unsafe extern "C" fn(*mut c_void, *mut DeviceProps) -> u32;
type CtlTempProps = unsafe extern "C" fn(*mut c_void, *mut TempProps) -> u32;
type CtlTempState = unsafe extern "C" fn(*mut c_void, *mut f64) -> u32;
type CtlMemProps = unsafe extern "C" fn(*mut c_void, *mut MemProps) -> u32;
type CtlMemState = unsafe extern "C" fn(*mut c_void, *mut MemState) -> u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MemModule {
    pub location: u32,
    pub total: u64,
    pub used: u64,
}

pub struct IntelGpus {
    module: HMODULE,
    api: *mut c_void,
    close: CtlClose,
    enum_devices: CtlEnum,
    device_props: CtlDeviceProps,
    enum_temp: Option<CtlEnum>,
    temp_props: Option<CtlTempProps>,
    temp_state: Option<CtlTempState>,
    enum_mem: Option<CtlEnum>,
    mem_props: Option<CtlMemProps>,
    mem_state: Option<CtlMemState>,
}

impl IntelGpus {
    pub fn open() -> Option<Self> {
        match unsafe { bind_module() } {
            Ok(gpus) => Some(gpus),
            Err(error) => {
                tracing::debug!("Intel IGCL unavailable: {error}");
                None
            }
        }
    }

    fn devices(&self) -> Vec<*mut c_void> {
        enum_handles(self.enum_devices, self.api)
    }

    fn reading(&self, device: *mut c_void) -> Option<ProbeReading> {
        let mut luid = [0u8; 8];
        let props = unsafe {
            let mut props = std::mem::zeroed::<DeviceProps>();
            props.size = size_of::<DeviceProps>() as u32;
            props.version = 2;
            props.device_id = luid.as_mut_ptr().cast();
            props.device_id_size = size_of::<[u8; 8]>() as u32;
            if (self.device_props)(device, &mut props) != 0 {
                return None;
            }
            props
        };
        if props.device_type != DEVICE_TYPE_GRAPHICS && props.device_type != 0 {
            return None;
        }
        let name = c_string(&props.name);
        let (vram_used, vram_total) = self.vram(device);
        Some(ProbeReading {
            name: if name.is_empty() {
                "Intel Graphics".into()
            } else {
                name
            },
            location: Some((
                props.bdf.bus as u32,
                props.bdf.device as u32,
                props.bdf.function as u32,
            )),
            temperature_c: self.temperature(device),
            vram_used,
            vram_total,
            usage_percent: None,
        })
    }

    fn temperature(&self, device: *mut c_void) -> Option<u32> {
        let (enum_temp, props_fn, state_fn) = (self.enum_temp?, self.temp_props?, self.temp_state?);
        let mut sensors = Vec::new();
        for handle in enum_handles(enum_temp, device) {
            let sensor_type = unsafe {
                let mut props = std::mem::zeroed::<TempProps>();
                props.size = size_of::<TempProps>() as u32;
                if props_fn(handle, &mut props) != 0 {
                    continue;
                }
                props.sensor_type
            };
            let mut value = 0f64;
            if unsafe { state_fn(handle, &mut value) } != 0 {
                continue;
            }
            sensors.push((sensor_type, value));
        }
        pick_temperature(&sensors)
    }

    fn vram(&self, device: *mut c_void) -> (Option<u64>, Option<u64>) {
        let (Some(enum_mem), Some(props_fn), Some(state_fn)) =
            (self.enum_mem, self.mem_props, self.mem_state)
        else {
            return (None, None);
        };
        let mut modules = Vec::new();
        for handle in enum_handles(enum_mem, device) {
            let props = unsafe {
                let mut props = std::mem::zeroed::<MemProps>();
                props.size = size_of::<MemProps>() as u32;
                (props_fn(handle, &mut props) == 0).then_some(props)
            };
            let state = unsafe {
                let mut state = std::mem::zeroed::<MemState>();
                state.size = size_of::<MemState>() as u32;
                (state_fn(handle, &mut state) == 0).then_some(state)
            };
            let Some(module) = mem_module(props.as_ref(), state.as_ref()) else {
                continue;
            };
            modules.push(module);
        }
        pick_vram(&modules)
    }
}

impl GpuProbe for IntelGpus {
    fn sample(&mut self) -> Vec<ProbeReading> {
        self.devices()
            .into_iter()
            .filter_map(|device| self.reading(device))
            .collect()
    }
}

impl Drop for IntelGpus {
    fn drop(&mut self) {
        unsafe {
            if !self.api.is_null() {
                (self.close)(self.api);
                self.api = std::ptr::null_mut();
            }
            let _ = FreeLibrary(self.module);
        }
    }
}

unsafe fn bind_module() -> Result<IntelGpus, String> {
    unsafe {
        let module = LoadLibraryW(w!("ControlLib.dll")).map_err(|error| error.to_string())?;
        match bind(module) {
            Ok(gpus) => Ok(gpus),
            Err(error) => {
                let _ = FreeLibrary(module);
                Err(error)
            }
        }
    }
}

unsafe fn bind(module: HMODULE) -> Result<IntelGpus, String> {
    unsafe {
        let init = proc::<CtlInit>(module, s!("ctlInit")).ok_or("ctlInit missing")?;
        let close = proc::<CtlClose>(module, s!("ctlClose")).ok_or("ctlClose missing")?;
        let enum_devices = proc::<CtlEnum>(module, s!("ctlEnumerateDevices"))
            .ok_or("ctlEnumerateDevices missing")?;
        let device_props = proc::<CtlDeviceProps>(module, s!("ctlGetDeviceProperties"))
            .ok_or("ctlGetDeviceProperties missing")?;
        let enum_temp = proc::<CtlEnum>(module, s!("ctlEnumTemperatureSensors"));
        let temp_props = proc::<CtlTempProps>(module, s!("ctlTemperatureGetProperties"));
        let temp_state = proc::<CtlTempState>(module, s!("ctlTemperatureGetState"));
        let enum_mem = proc::<CtlEnum>(module, s!("ctlEnumMemoryModules"));
        let mem_props = proc::<CtlMemProps>(module, s!("ctlMemoryGetProperties"));
        let mem_state = proc::<CtlMemState>(module, s!("ctlMemoryGetState"));
        let temp_ready = enum_temp.is_some() && temp_props.is_some() && temp_state.is_some();
        let mem_ready = enum_mem.is_some() && mem_props.is_some() && mem_state.is_some();
        if !temp_ready && !mem_ready {
            return Err("IGCL exports have no temperature or VRAM entry points".into());
        }
        let mut args = std::mem::zeroed::<InitArgs>();
        args.size = size_of::<InitArgs>() as u32;
        args.app_version = APP_VERSION;
        args.flags = INIT_USE_LEVEL_ZERO;
        let mut api = std::ptr::null_mut();
        let status = init(&mut args, &mut api);
        if status != 0 || api.is_null() {
            return Err(format!("ctlInit returned {status:#x}"));
        }
        Ok(IntelGpus {
            module,
            api,
            close,
            enum_devices,
            device_props,
            enum_temp: temp_ready.then_some(enum_temp).flatten(),
            temp_props: temp_ready.then_some(temp_props).flatten(),
            temp_state: temp_ready.then_some(temp_state).flatten(),
            enum_mem: mem_ready.then_some(enum_mem).flatten(),
            mem_props: mem_ready.then_some(mem_props).flatten(),
            mem_state: mem_ready.then_some(mem_state).flatten(),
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

fn enum_handles(enumerate: CtlEnum, parent: *mut c_void) -> Vec<*mut c_void> {
    unsafe {
        let mut count = 0u32;
        if enumerate(parent, &mut count, std::ptr::null_mut()) != 0
            || !(1..=MAX_HANDLES).contains(&count)
        {
            return Vec::new();
        }
        let mut handles = vec![std::ptr::null_mut(); count as usize];
        if enumerate(parent, &mut count, handles.as_mut_ptr()) != 0 {
            return Vec::new();
        }
        handles.truncate(count as usize);
        handles
            .into_iter()
            .filter(|handle| !handle.is_null())
            .collect()
    }
}

/// GPU die temperature, then the package maximum. Minimum and memory sensors are ignored.
pub(crate) fn pick_temperature(sensors: &[(u32, f64)]) -> Option<u32> {
    [TEMP_GPU, TEMP_GLOBAL].iter().find_map(|kind| {
        sensors.iter().find_map(|(sensor_type, value)| {
            (*sensor_type == *kind).then(|| celsius(*value)).flatten()
        })
    })
}

fn celsius(value: f64) -> Option<u32> {
    if !value.is_finite() || value <= 0.0 || value > 200.0 {
        return None;
    }
    Some(value.round() as u32)
}

fn mem_module(props: Option<&MemProps>, state: Option<&MemState>) -> Option<MemModule> {
    let total = state
        .filter(|state| state.total > 0)
        .map(|state| state.total)
        .or_else(|| {
            props
                .map(|props| props.physical_size)
                .filter(|size| *size > 0)
        })?;
    let used = state
        .filter(|state| state.total >= state.free)
        .map(|state| state.total - state.free)
        .unwrap_or(0);
    Some(MemModule {
        location: props.map(|props| props.location).unwrap_or(MEM_LOC_DEVICE),
        total,
        used,
    })
}

/// On-board memory when the card has it, otherwise the shared iGPU heap.
pub(crate) fn pick_vram(modules: &[MemModule]) -> (Option<u64>, Option<u64>) {
    let device: Vec<&MemModule> = modules
        .iter()
        .filter(|module| module.location == MEM_LOC_DEVICE && module.total > 0)
        .collect();
    let chosen: Vec<&MemModule> = if device.is_empty() {
        modules
            .iter()
            .filter(|module| module.location == MEM_LOC_SYSTEM && module.total > 0)
            .collect()
    } else {
        device
    };
    if chosen.is_empty() {
        return (None, None);
    }
    let total = chosen.iter().map(|module| module.total).sum();
    let used = chosen.iter().map(|module| module.used).sum();
    (Some(used), Some(total))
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

    fn module(location: u32, total: u64, used: u64) -> MemModule {
        MemModule {
            location,
            total,
            used,
        }
    }

    #[test]
    fn temperature_uses_the_gpu_sensor_before_the_package_sensor() {
        let sensors = [(TEMP_GLOBAL, 70.4), (TEMP_GPU, 61.6), (3, 20.0), (2, 55.0)];
        assert_eq!(pick_temperature(&sensors), Some(62));
        assert_eq!(pick_temperature(&[(TEMP_GLOBAL, 70.2)]), Some(70));
        assert_eq!(pick_temperature(&[(3, 40.0), (4, 30.0)]), None);
    }

    #[test]
    fn vram_prefers_onboard_memory_over_the_shared_heap() {
        let modules = [
            module(MEM_LOC_SYSTEM, 16 << 30, 4 << 30),
            module(MEM_LOC_DEVICE, 8 << 30, 2 << 30),
        ];
        assert_eq!(pick_vram(&modules), (Some(2 << 30), Some(8 << 30)));
        assert_eq!(
            pick_vram(&[module(MEM_LOC_SYSTEM, 512 << 20, 128 << 20)]),
            (Some(128 << 20), Some(512 << 20))
        );
    }

    #[test]
    fn reads_the_installed_intel_adapter() {
        let Some(mut intel) = IntelGpus::open() else {
            return;
        };
        let readings = intel.sample();
        assert!(
            readings
                .iter()
                .any(|gpu| gpu.temperature_c.is_some() || gpu.vram_total.is_some()),
            "IGCL reported no temperature or VRAM: {readings:?}"
        );
    }
}
