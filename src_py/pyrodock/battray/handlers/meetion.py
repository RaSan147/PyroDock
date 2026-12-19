from __future__ import annotations

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

BATTERY_QUERY = bytes([0xB5, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00])


def is_receiver(device: HidDevice) -> bool:
    return (
        device.vid == 0x05AC
        and device.pid == 0x024F
        and device.product.strip().lower() == "meetion wireless"
        and device.usage_page == 0xFFB5
        and device.usage == 1
        and device.input_len == 8
        and device.output_len == 8
        and device.feature_len == 0
    )


def parse_report(report: bytes) -> int | None:
    if len(report) != 8 or report[0] != 0xB5 or report[1] != 0x01 or report[2] != 0x01:
        return None
    if not 0 <= report[3] <= 100:
        return None
    return report[3]


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    for device in hid:
        if not is_receiver(device) or device.container_id in claimed:
            continue
        if device.container_id in seen:
            continue
        handle = transport.open_rw_overlapped(device)
        handle.flush_queue()
        if not handle.write_overlapped(BATTERY_QUERY, 150):
            continue
        reply = bytearray(8)
        percent = None
        for _ in range(3):
            length = handle.read_overlapped(reply, 180)
            if length is None:
                break
            percent = parse_report(bytes(reply[:length]))
            if percent is not None:
                break
        if percent is None:
            continue
        seen.add(device.container_id or device.path)
        result.append(
            DeviceBattery.create(
                device.stable_id("meetion:btm010r"),
                "Meetion BTM010R",
                DeviceKind.Mouse,
                ConnectionType.Wireless24G,
                percent,
                ChargeStatus.Unknown,
                container_id=device.container_id,
            )
        )
    return result