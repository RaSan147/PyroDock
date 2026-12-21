use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviceKind {
    Mouse,
    Headset,
    Gamepad,
    Keyboard,
    Speaker,
    Phone,
    Bluetooth,
    Laptop,
    Ups,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Headset => "headset",
            DeviceKind::Gamepad => "gamepad",
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Speaker => "speaker",
            DeviceKind::Phone => "phone",
            DeviceKind::Bluetooth => "bluetooth",
            DeviceKind::Laptop => "laptop",
            DeviceKind::Ups => "ups",
        }
    }

    /// Icon name used for the device's card avatar.
    pub fn icon(self) -> &'static str {
        match self {
            DeviceKind::Mouse => "mouse",
            DeviceKind::Headset => "headset",
            DeviceKind::Gamepad => "gamepad",
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Speaker => "speaker",
            DeviceKind::Phone => "phone",
            DeviceKind::Bluetooth => "bluetooth",
            DeviceKind::Laptop => "laptop",
            DeviceKind::Ups => "ups",
        }
    }

    #[allow(dead_code)]
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mouse" => Some(DeviceKind::Mouse),
            "headset" => Some(DeviceKind::Headset),
            "gamepad" => Some(DeviceKind::Gamepad),
            "keyboard" => Some(DeviceKind::Keyboard),
            "speaker" => Some(DeviceKind::Speaker),
            "phone" => Some(DeviceKind::Phone),
            "bluetooth" => Some(DeviceKind::Bluetooth),
            "laptop" => Some(DeviceKind::Laptop),
            "ups" => Some(DeviceKind::Ups),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn cycle_user_kind(self) -> Self {
        match self {
            DeviceKind::Mouse => DeviceKind::Headset,
            DeviceKind::Headset => DeviceKind::Keyboard,
            DeviceKind::Keyboard => DeviceKind::Gamepad,
            DeviceKind::Gamepad => DeviceKind::Speaker,
            DeviceKind::Speaker => DeviceKind::Phone,
            DeviceKind::Phone => DeviceKind::Bluetooth,
            DeviceKind::Bluetooth | DeviceKind::Laptop | DeviceKind::Ups => DeviceKind::Mouse,
        }
    }
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceKind::Mouse => write!(f, "Mouse"),
            DeviceKind::Headset => write!(f, "Headset"),
            DeviceKind::Gamepad => write!(f, "Gamepad"),
            DeviceKind::Keyboard => write!(f, "Keyboard"),
            DeviceKind::Speaker => write!(f, "Speaker"),
            DeviceKind::Phone => write!(f, "Phone"),
            DeviceKind::Bluetooth => write!(f, "Bluetooth"),
            DeviceKind::Laptop => write!(f, "Laptop"),
            DeviceKind::Ups => write!(f, "Ups"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    Wireless24G,
    Bluetooth,
    Usb,
    Internal,
    PhoneLink,
}

impl ConnectionType {
    pub fn label(self) -> &'static str {
        match self {
            ConnectionType::Wireless24G => "2.4 GHz",
            ConnectionType::Bluetooth => "Bluetooth",
            ConnectionType::Usb => "USB",
            ConnectionType::Internal => "Internal",
            ConnectionType::PhoneLink => "Phone Link",
        }
    }
}

impl std::fmt::Display for ConnectionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectionType::Wireless24G => write!(f, "2.4 GHz"),
            ConnectionType::Bluetooth => write!(f, "Bluetooth"),
            ConnectionType::Usb => write!(f, "USB"),
            ConnectionType::Internal => write!(f, "Internal"),
            ConnectionType::PhoneLink => write!(f, "Phone Link"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeStatus {
    Discharging,
    Charging,
    Full,
    Sleeping,
    Disconnected,
    #[allow(dead_code)]
    Paused,
    Unknown,
}

impl ChargeStatus {
    pub fn label(self) -> &'static str {
        match self {
            ChargeStatus::Discharging => "Discharging",
            ChargeStatus::Charging => "Charging",
            ChargeStatus::Full => "Full",
            ChargeStatus::Sleeping => "Sleeping",
            ChargeStatus::Disconnected => "Disconnected",
            ChargeStatus::Paused => "Paused",
            ChargeStatus::Unknown => "Unknown",
        }
    }
}

impl std::fmt::Display for ChargeStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChargeStatus::Discharging => write!(f, "Discharging"),
            ChargeStatus::Charging => write!(f, "Charging"),
            ChargeStatus::Full => write!(f, "Full"),
            ChargeStatus::Sleeping => write!(f, "Sleeping"),
            ChargeStatus::Disconnected => write!(f, "Disconnected"),
            ChargeStatus::Paused => write!(f, "Paused"),
            ChargeStatus::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryEta {
    Measured(u32),
    #[allow(dead_code)]
    Estimated(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BatteryParts {
    pub left: Option<(u8, bool)>,
    pub right: Option<(u8, bool)>,
    pub case: Option<(u8, bool)>,
}

impl BatteryParts {
    pub fn lowest_earbud(self) -> Option<(u8, bool)> {
        [self.left, self.right]
            .into_iter()
            .flatten()
            .min_by_key(|&(level, charging)| (level, charging))
    }
}

#[derive(Debug, Clone)]
pub struct DeviceBattery {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub connection: ConnectionType,
    pub percent: Option<u8>,
    pub status: ChargeStatus,
    pub container_id: Option<String>,
    pub eta_minutes: Option<BatteryEta>,
    pub since_charge_mins: Option<u32>,
    pub battery_parts: Option<BatteryParts>,
    pub history_points: Vec<u8>,
    pub last_seen: Instant,
}

impl DeviceBattery {
    pub fn has_stable_identity(&self) -> bool {
        is_persistent_device_id(&self.id)
    }

    #[allow(dead_code)]
    pub fn is_charging(&self) -> bool {
        matches!(self.status, ChargeStatus::Charging)
    }

    pub fn is_inactive(&self) -> bool {
        matches!(
            self.status,
            ChargeStatus::Sleeping | ChargeStatus::Disconnected | ChargeStatus::Paused
        )
    }

    pub fn is_sleeping(&self) -> bool {
        matches!(self.status, ChargeStatus::Sleeping)
    }
}

pub fn is_persistent_device_id(id: &str) -> bool {
    !id.starts_with("xinput:")
}
