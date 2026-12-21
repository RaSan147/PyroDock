from __future__ import annotations

from .hid import (
    HidChannel,
    HidDevice,
    ScriptedTransport,
    Transport,
    WindowsHidTransport,
)
from .history import BatteryHistory
from .model import (
    BatteryEta,
    BatteryParts,
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
)
from .poller import DevicePoller

__all__ = [
    "BatteryEta",
    "BatteryHistory",
    "BatteryParts",
    "ChargeStatus",
    "ConnectionType",
    "DeviceBattery",
    "DeviceKind",
    "DevicePoller",
    "HidChannel",
    "HidDevice",
    "ScriptedTransport",
    "Transport",
    "WindowsHidTransport",
    "poll_all",
]


def poll_all(
    transport: Transport | None = None,
    include_system_power: bool = True,
) -> list[DeviceBattery]:
    if transport is None:
        transport = WindowsHidTransport()
    return DevicePoller().poll_all(
        transport,
        include_system_power=include_system_power,
    )