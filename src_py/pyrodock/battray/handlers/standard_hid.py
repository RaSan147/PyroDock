from __future__ import annotations

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind


def _looks_like_battery(report: bytes, report_id: int) -> tuple[int, ChargeStatus] | None:
    if len(report) < 2 or report[0] != report_id:
        return None
    percent = report[1]
    if percent > 100:
        return None
    flags = report[2] if len(report) >= 3 else 0
    if flags & 0x04:
        status = ChargeStatus.Discharging
    elif flags & 0x01:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    elif percent >= 100:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _read_generic(device: HidDevice, handle) -> tuple[int, ChargeStatus] | None:
    maximum = min(max(device.feature_len, 2), 0x80)
    for report_id in range(maximum):
        buffer = bytearray(max(device.feature_len, 2))
        buffer[0] = report_id
        if not handle.get_feature(buffer):
            continue
        parsed = _looks_like_battery(bytes(buffer), report_id)
        if parsed is not None and parsed[0] > 0:
            return parsed
    return None


def poll(
    hid: list[HidDevice],
    existing: list[DeviceBattery],
    transport,
) -> list[DeviceBattery]:
    claimed = {
        (device.container_id or device.path)
        for device in existing
        if device.container_id or device.id.startswith("standard:")
    }
    result: list[DeviceBattery] = []
    seen: set[str] = set()
    for device in hid:
        if device.usage_page in {0x000D, 0x0084, 0x0085} or not device.product:
            continue
        if device.input_len < 2 and device.feature_len < 2:
            continue
        key = device.physical_key
        if key in claimed or key in seen:
            continue
        handle = transport.open_feature(device)
        parsed = _read_generic(device, handle)
        if parsed is None:
            continue
        seen.add(key)
        connection = (
            ConnectionType.Bluetooth
            if "bt" in device.path.lower()
            else ConnectionType.Wireless24G
            if "receiver" in device.product.lower() or "dongle" in device.product.lower()
            else ConnectionType.Usb
        )
        result.append(
            DeviceBattery.create(
                device.stable_id(f"standard:{device.vid:04x}:{device.pid:04x}"),
                device.product,
                DeviceKind.Bluetooth,
                connection,
                parsed[0],
                parsed[1],
                container_id=device.container_id,
            )
        )
    return result