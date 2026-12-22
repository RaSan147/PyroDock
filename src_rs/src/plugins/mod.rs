pub mod battery;
pub mod battray_providers;
pub mod currency;
pub mod display;
pub mod gpu;
mod gpu_adapters;
mod gpu_adl;
mod gpu_intel;
mod gpu_nvml;
mod gpu_probe;
pub mod obs;
pub mod system;
pub mod vpn;
mod vpn_client;
mod vpn_nord;
mod vpn_openvpn;
mod vpn_process;
mod vpn_warp;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use crate::config::Config;
use crate::plugin::Plugin;
use gpui::{App, Window};

pub fn all(
    config: Rc<RefCell<Config>>,
    runtime: &tokio::runtime::Handle,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Box<dyn Plugin>> {
    let mut plugins: Vec<Box<dyn Plugin>> = vec![
        Box::new(battery::BatteryPlugin::new(
            runtime,
            config
                .borrow()
                .path()
                .parent()
                .unwrap_or(Path::new(""))
                .join("battery_history.json"),
        )),
        Box::new(vpn::VpnPlugin::new()),
        Box::new(gpu::GpuPlugin::new(config.clone())),
        Box::new(system::SystemPlugin::new()),
        Box::new(obs::ObsPlugin::new(
            config.clone(),
            runtime,
            window,
            cx,
        )),
        Box::new(currency::CurrencyPlugin::new(config.clone(), window, cx)),
        Box::new(display::DisplayPlugin::new()),
    ];
    plugins.sort_by_key(|plugin| (plugin.priority(), plugin.id()));
    plugins
}
