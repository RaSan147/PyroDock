from __future__ import annotations

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

_RECEIVERS = {
    (0x05AC, 0x024F): ("mi_03",),
    (0x0C45, 0xFEFE): ("mi_03",),
    (0x0C45, 0xFDFD): ("mi_03",),
    (0x342D, 0xE411): ("mi_01",),
    (0x342D, 0xE489): ("mi_02",),
    (0x388D, 0x0002): ("mi_02",),
}


def _matches(device: HidDevice) -> bool:
    interfaces = _RECEIVERS.get((device.vid, device.pid))
    if interfaces is None:
        return False
    if (device.usage_page, device.usage, device.input_len, device.output_len) != (0xFF60, 0x61, 33, 33):
        return False
    path = device.path.lower()
    return any(interface in path for interface in interfaces)


def _flow2_receiver(device: HidDevice, hid: list[HidDevice]) -> bool:
    if (device.vid, device.pid) != (0x388D, 0x0002) or not device.container_id:
        return False
    return any(
        (other.vid, other.pid, other.usage_page, other.usage) == (device.vid, device.pid, 1, 0)
        and other.container_id == device.container_id
        and other.input_len == 64
        and other.output_len == 64
        and other.feature_len == 0
        and "mi_00" in other.path.lower()
        for other in hid
    )


def parse_report(report: bytes, flow2: bool) -> int | None:
    if len(report) != 33 or report[:4] != bytes([0, 0x20, 1, 0]):
        return None
    percent = report[4]
    if flow2:
        if report[5:10] != bytes([1, 0x4C, 0x46, 0x32, 0x01]):
            return None
        if sum(report[1:32]) & 0xFF != report[32]:
            return None
    elif percent == 0:
        return None
    return percent


def _poll(device: HidDevice, flow2: bool, transport) -> int | None:
    handle = transport.open_rw_overlapped(device)
    request = bytearray(33)
    request[1] = 0x20
    request[2] = 1
    request[32] = 0x21
    if not handle.write_overlapped(bytes(request), 500):
        return None
    reply = bytearray(33)
    length = handle.read_overlapped(reply, 500)
    if length is None:
        return None
    return parse_report(bytes(reply[:length]), flow2)


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    for device in hid:
        if not _matches(device) or device.container_id in claimed:
            continue
        flow2 = (device.vid, device.pid) == (0x388D, 0x0002)
        if flow2 and not _flow2_receiver(device, hid):
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        percent = _poll(device, flow2, transport)
        if percent is None:
            continue
        seen.add(key)
        name = "Lofree Flow2 84" if flow2 else (
            device.product or f"Wireless Keyboard ({device.vid:04X}:{device.pid:04X})"
        )
        result.append(
            DeviceBattery.create(
                device.stable_id(f"sonix:{device.vid:04x}:{device.pid:04x}"),
                name,
                DeviceKind.Keyboard,
                ConnectionType.Wireless24G,
                percent,
                ChargeStatus.Unknown,
                container_id=device.container_id,
            )
        )
    return result