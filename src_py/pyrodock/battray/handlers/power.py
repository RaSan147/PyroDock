from __future__ import annotations

import ctypes
import ctypes.wintypes as wt

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind


class _SystemPowerStatus(ctypes.Structure):
    _fields_ = [
        ("ac_line_status", ctypes.c_ubyte),
        ("battery_flag", ctypes.c_ubyte),
        ("battery_life_percent", ctypes.c_ubyte),
        ("system_status_flag", ctypes.c_ubyte),
        ("battery_life_time", wt.DWORD),
        ("battery_full_life_time", wt.DWORD),
    ]


_kernel32 = ctypes.WinDLL("kernel32", use_last_error=True) if ctypes.WinDLL is not None else None
if _kernel32 is not None:
    _kernel32.GetSystemPowerStatus.argtypes = [ctypes.POINTER(_SystemPowerStatus)]
    _kernel32.GetSystemPowerStatus.restype = wt.BOOL


def _parse_system_power_status(status: _SystemPowerStatus) -> tuple[int, ChargeStatus] | None:
    if (status.battery_flag & 0x80) or status.battery_flag == 255 or status.battery_life_percent > 100:
        return None
    percent = status.battery_life_percent
    charging = bool(status.battery_flag & 0x08)
    if status.ac_line_status == 1:
        if percent >= 100 and not charging:
            return percent, ChargeStatus.Full
        return percent, ChargeStatus.Charging
    if charging:
        return percent, ChargeStatus.Charging
    return percent, ChargeStatus.Discharging


def _parse_ups_reply(report_id: int, buffer: bytes) -> tuple[int, ChargeStatus] | None:
    if not buffer or all(byte == 0 for byte in buffer):
        return None
    percent = buffer[1] if buffer[0] == report_id else buffer[0]
    if percent > 100:
        return None
    flags = buffer[2] if len(buffer) >= 3 else 0
    if flags & 0x04:
        status = ChargeStatus.Discharging
    elif flags & 0x01:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    elif percent >= 100:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Discharging
    return percent, status


def poll(
    hid: list[HidDevice],
    existing: list[DeviceBattery],
    transport,
    include_system_power: bool = True,
) -> list[DeviceBattery]:
    result: list[DeviceBattery] = []
    if include_system_power and _kernel32 is not None:
        status = _SystemPowerStatus()
        if _kernel32.GetSystemPowerStatus(ctypes.byref(status)) != 0:
            parsed = _parse_system_power_status(status)
            if parsed is not None:
                result.append(
                    DeviceBattery.create(
                        "sys:laptop",
                        "System Battery",
                        DeviceKind.Laptop,
                        "Internal",
                        parsed[0],
                        parsed[1],
                    )
                )
    claimed = {
        device.container_id
        for device in existing
        if device.container_id and device.kind == DeviceKind.Ups
    }
    seen: set[str] = set()
    for device in hid:
        if device.usage_page != 0x0084 or device.feature_len < 2:
            continue
        key = device.physical_key
        if key in seen or key in claimed:
            continue
        handle = transport.open_feature(device)
        length = min(max(device.feature_len, 2), 65)
        for report_id in (0x0C, 0x08, 0x0D):
            buffer = bytearray(length)
            buffer[0] = report_id
            if handle.get_feature(buffer):
                parsed = _parse_ups_reply(report_id, bytes(buffer))
                if parsed is not None:
                    seen.add(key)
                    result.append(
                        DeviceBattery.create(
                            device.stable_id(f"ups:{device.vid:04x}:{device.pid:04x}"),
                            device.product or "USB UPS",
                            DeviceKind.Ups,
                            ConnectionType.Usb,
                            parsed[0],
                            parsed[1],
                            container_id=device.container_id,
                        )
                    )
                    break
    return result