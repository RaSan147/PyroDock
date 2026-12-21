from __future__ import annotations

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

SONY_VID = 0x054C
PID_DUALSENSE = 0x0CE6
PID_DUALSENSE_EDGE = 0x0DF2
PID_DS4_V1 = 0x05C4
PID_DS4_V2 = 0x09CC


def parse_dualsense(raw: int) -> tuple[int | None, ChargeStatus]:
    level = raw & 0x0F
    state = (raw >> 4) & 0x0F
    percent = min(level * 10 + 5, 100)
    if state == 0x00:
        return percent, ChargeStatus.Discharging
    if state == 0x01:
        return percent, ChargeStatus.Charging
    if state == 0x02:
        return 100, ChargeStatus.Full
    return percent, ChargeStatus.Unknown


def parse_ds4(raw: int) -> tuple[int | None, ChargeStatus]:
    level = raw & 0x0F
    charging = bool(raw & 0x10)
    if charging:
        if level >= 11:
            return 100, ChargeStatus.Full
        return min(level * 10, 100), ChargeStatus.Charging
    return min(level * 10 + 5, 100), ChargeStatus.Discharging


def _is_bluetooth(path: str) -> bool:
    lowered = path.lower()
    return "00001124" in lowered or "bth" in lowered


def _read_dualsense(device: HidDevice, is_bt: bool, transport) -> tuple[int | None, ChargeStatus] | None:
    length = max(device.input_len, 78 if is_bt else 64)
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    reply = bytearray(length)
    for _ in range(5):
        read = handle.read_overlapped(reply, 180)
        if read is None:
            continue
        if is_bt and reply[0] == 0x31 and read > 54:
            return parse_dualsense(reply[54])
        if not is_bt and reply[0] == 0x01 and read > 53:
            return parse_dualsense(reply[53])
        if is_bt and reply[0] == 0x01:
            break
    if is_bt:
        feature = bytearray(max(device.feature_len, 41))
        feature[0] = 0x05
        handle.get_feature(feature)
        handle.flush_queue()
        for _ in range(5):
            read = handle.read_overlapped(reply, 180)
            if read is not None and reply[0] == 0x31 and read > 54:
                return parse_dualsense(reply[54])
    return None


def _read_ds4(device: HidDevice, is_bt: bool, transport) -> tuple[int | None, ChargeStatus] | None:
    length = max(device.input_len, 78 if is_bt else 64)
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    reply = bytearray(length)
    for attempt in range(2):
        read = handle.read_overlapped(reply, 220)
        if read is not None:
            if is_bt and reply[0] == 0x11 and read > 32:
                return parse_ds4(reply[32])
            if not is_bt and reply[0] == 0x01 and read > 30:
                return parse_ds4(reply[30])
        if is_bt and attempt == 0:
            feature = bytearray(max(device.feature_len, 37))
            feature[0] = 0x02
            handle.get_feature(feature)
            handle.flush_queue()
    return None


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    result: list[DeviceBattery] = []
    seen: set[str] = set()
    for device in hid:
        if device.vid != SONY_VID or device.usage_page != 0x0001 or device.usage != 0x0005:
            continue
        if device.container_id in claimed or device.path in seen:
            continue
        if device.pid not in {PID_DUALSENSE, PID_DUALSENSE_EDGE, PID_DS4_V1, PID_DS4_V2}:
            continue
        seen.add(device.path)
        is_bt = _is_bluetooth(device.path)
        reading = (
            _read_dualsense(device, is_bt, transport)
            if device.pid in {PID_DUALSENSE, PID_DUALSENSE_EDGE}
            else _read_ds4(device, is_bt, transport)
        )
        if reading is None:
            continue
        percent, status = reading
        default = (
            "DualSense Wireless Controller"
            if device.pid == PID_DUALSENSE
            else "DualSense Edge"
            if device.pid == PID_DUALSENSE_EDGE
            else "DualShock 4"
        )
        result.append(
            DeviceBattery.create(
                device.stable_id(f"sony:{device.pid:04x}:{'bt' if is_bt else 'usb'}"),
                device.product or default,
                DeviceKind.Gamepad,
                ConnectionType.Bluetooth if is_bt else ConnectionType.Usb,
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result