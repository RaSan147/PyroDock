//! One view shape for every VPN client.
//!
//! The dock loop never names Warp, NordVPN, or OpenVPN. Each client owns its
//! process, status, profiles, and extra controls.

use crate::plugin::MenuEntry;

#[derive(Clone)]
pub struct ProfileView {
    pub id: String,
    pub label: String,
}

#[derive(Clone)]
pub struct ControlView {
    pub key: &'static str,
    pub label: String,
}

#[derive(Clone)]
pub struct ClientView {
    pub id: String,
    pub product: String,
    pub installed: bool,
    pub state: String,
    pub title: String,
    pub header: String,
    pub active_profile: String,
    pub profiles: Vec<ProfileView>,
    pub menu: Vec<MenuEntry>,
    pub controls: Vec<ControlView>,
    pub dropdowns: Vec<(String, Vec<MenuEntry>)>,
    pub message: Option<String>,
}

pub trait VpnClient: Send {
    fn id(&self) -> &'static str;
    fn poll(&mut self) -> ClientView;
    fn connect(&mut self, profile: &str) -> Result<(), String>;
    fn disconnect(&mut self) -> Result<(), String>;
    fn refresh(&mut self) {}
    fn apply(&mut self, _action: &str) -> Result<bool, String> {
        Ok(false)
    }
}
