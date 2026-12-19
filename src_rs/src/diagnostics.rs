use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    static ACTIVE: RefCell<Option<DiagnosticsState>> = const { RefCell::new(None) };
}

#[derive(Default)]
pub struct DiagnosticsState {
    pub observations: HashMap<ProbeKey, Observation>,
}

#[derive(Default, Clone)]
pub struct Observation {
    pub opened: u32,
    pub open_errors: u32,
    pub reads: u32,
    pub writes: u32,
    pub timeouts: u32,
    pub io_errors: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProbeKey(&'static str, usize);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IoOutcome {
    Read,
    Write,
    Timeout,
    Error,
}

pub fn opened(_path: &[u16], _success: bool) -> Option<ProbeKey> {
    None
}

pub fn io(_probe: Option<ProbeKey>, _outcome: IoOutcome) {}

pub fn capture<T>(f: impl FnOnce() -> T) -> T {
    f()
}

pub fn inventory(_entries: &[crate::hid_util::HidDeviceEntry]) {}

pub fn probe<T>(f: impl FnOnce() -> Vec<T>) -> Vec<T> {
    f()
}

pub struct Diagnostics;

impl Diagnostics {
    pub fn new() -> Self {
        Self
    }
}
