from __future__ import annotations

import ctypes
import ctypes.wintypes as wt

from ..hid import HidDevice
from ..model import (
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
)


class _XINPUT_BATTERY_INFORMATION(ctypes.Structure):
    _fields_ = [
        ("BatteryType", ctypes.c_ubyte),
        ("BatteryLevel", ctypes.c_ubyte),
        ("TerminalVoltage", wt.WORD),
    ]


_xinput = ctypes.WinDLL("xinput1_4") if ctypes.WinDLL is not None else None
if _xinput is not None:
    _xinput.XInputGetBatteryInformation.argtypes = [
        wt.DWORD,
        ctypes.c_ubyte,
        ctypes.POINTER(_XINPUT_BATTERY_INFORMATION),
    ]
    _xinput.XInputGetBatteryInformation.restype = wt.DWORD

BATTERY_DEVTYPE_GAMEPAD = 0x00
BATTERY_LEVEL_EMPTY = 0
BATTERY_LEVEL_LOW = 1
BATTERY_LEVEL_MEDIUM = 2
BATTERY_LEVEL_FULL = 3
BATTERY_TYPE_ALKALINE = 0
BATTERY_TYPE_NIMH = 1


def _map_level(battery_type: int, level: int) -> int | None:
    if battery_type not in {BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH}:
        return None
    return {
        BATTERY_LEVEL_EMPTY: 5,
        BATTERY_LEVEL_LOW: 25,
        BATTERY_LEVEL_MEDIUM: 65,
        BATTERY_LEVEL_FULL: 100,
    }.get(level)


_XBOX_NAME_TEMPLATE = "Xbox Wireless Controller"


def _poll_xinput() -> list[DeviceBattery]:
    if _xinput is None:
        return []
    result: list[DeviceBattery] = []
    for index in range(4):
        info = _XINPUT_BATTERY_INFORMATION()
        if _xinput.XInputGetBatteryInformation(index, BATTERY_DEVTYPE_GAMEPAD, ctypes.byref(info)) != 0:
            continue
        percent = _map_level(info.BatteryType, info.BatteryLevel)
        if percent is None:
            continue
        name = (
            _XBOX_NAME_TEMPLATE
            if index == 0
            else f"{_XBOX_NAME_TEMPLATE} #{index + 1}"
        )
        result.append(
            DeviceBattery.create(
                f"xinput:{index}",
                name,
                DeviceKind.Gamepad,
                ConnectionType.Wireless24G,
                percent,
                ChargeStatus.Discharging,
            )
        )
    return result


def _parse_switch_pro(reply: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(reply) < 3 or reply[0] not in (0x30, 0x21):
        return None
    nibble = (reply[2] >> 4) & 0x0F
    charging = bool(nibble & 0x01)
    step = nibble & 0x0E
    percent = {8: 100, 6: 70, 4: 35, 2: 10, 0: 0}.get(step)
    if percent is None:
        return None
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _poll_switch_pro(
    hid: list[HidDevice], transport
) -> list[DeviceBattery]:
    result: list[DeviceBattery] = []
    seen: set[str] = set()
    for device in hid:
        if device.vid != 0x057E or device.pid != 0x2009 or device.input_len < 3:
            continue
        if device.physical_key() in seen:
            continue
        handle = transport.open_read(device)
        handle.flush_queue()
        reply = bytearray(device.input_len)
        reading = None
        for _ in range(4):
            length = handle.read_overlapped(reply, 220)
            if length is None:
                break
            parsed = _parse_switch_pro(bytes(reply[:length]))
            if parsed is not None:
                reading = parsed
                break
        if reading is None:
            continue
        seen.add(device.physical_key())
        result.append(
            DeviceBattery.create(
                device.stable_id("nintendo:2009"),
                device.product or "Nintendo Switch Pro Controller",
                DeviceKind.Gamepad,
                ConnectionType.Bluetooth if "bth" in device.path.lower() or "00001124" in device.path.lower() else ConnectionType.Usb,
                reading[0],
                reading[1],
                container_id=device.container_id,
            )
        )
    return result


def poll(
    hid: list[HidDevice], existing: list[DeviceBattery], transport
) -> list[DeviceBattery]:
    return _poll_switch_pro(hid, transport) + _poll_xinput()