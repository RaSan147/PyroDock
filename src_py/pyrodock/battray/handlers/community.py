from __future__ import annotations

import time
from itertools import pairwise

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind
from . import oem, sonix

VID_ENDGAME_GEAR = 0x3367
VID_FINALMOUSE = 0x361D
VID_YICHIP_AKKO = 0x3151
VID_KEYCHRON = 0x3434
VID_APPLE_USB = 0x05AC
VID_APPLE_BT = 0x004C
VID_NUPHY = 0x19F5


def parse_endgame_gear_reply(buf: bytes) -> int | None:
    start = 1 if buf[:1] == b"\x00" else 0
    packet = buf[start:]
    if len(packet) <= 16 or packet[0] != 0xA1 or packet[1] != 0x01:
        return None
    percent = packet[16]
    return percent if percent <= 100 else None


def mv_to_percent(mv: int) -> int:
    curve = (
        (4150, 100),
        (4050, 88),
        (3950, 72),
        (3860, 52),
        (3780, 32),
        (3700, 15),
        (3550, 3),
        (3500, 0),
    )
    if mv >= curve[0][0]:
        return 100
    if mv <= curve[-1][0]:
        return 0
    for index, (low, low_pct) in enumerate(pairwise(curve)):
        high, high_pct = curve[index + 1]
        if mv >= low:
            return low_pct + ((mv - low) * (high_pct - low_pct)) // (high - low)
    return 0


def parse_finalmouse_voltage_reply(buf: bytes) -> int | None:
    start = 1 if buf[:1] == b"\x00" else 0
    packet = buf[start:]
    position = packet.find(b"\x05\x04\x05\x02")
    if position < 0:
        return None
    mv = int.from_bytes(packet[position + 4 : position + 6], "little")
    if 3200 <= mv <= 4400:
        return mv_to_percent(mv)
    return None


def parse_yichip_3151_reply(buf: bytes) -> tuple[int, ChargeStatus] | None:
    if len(buf) < 6:
        return None
    packet = buf[1:] if buf[0] in {0x00, 0xF7, 0x83} and len(buf) >= 7 else buf
    if not any(packet):
        return None
    percent = packet[1]
    if percent > 100:
        return None
    charging = len(packet) > 5 and packet[5] == 1
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_keychron_mouse_reply(buf: bytes) -> tuple[int, ChargeStatus] | None:
    start = 1 if buf[:1] == b"\x00" else 0
    packet = buf[start:]
    if len(packet) < 4 or packet[0] != 0xB4:
        return None
    percent = packet[1]
    if percent > 100:
        return None
    charging = packet[2] == 1
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_keychron_8k_mouse_reply(report: bytes) -> int | None:
    payload = report[1:] if report[:1] == b"\x00" else report
    if not payload.startswith(b"\xB4\x06"):
        return None
    percent = payload[20] if len(payload) > 20 else None
    return percent if percent is not None and percent <= 100 else None


def keychron_8k_connection(pid: int) -> ConnectionType | None:
    if pid in {0xD048, 0xD049}:
        return ConnectionType.Usb
    if pid == 0xD028:
        return ConnectionType.Wireless24G
    return None


def is_keychron_8k_collection(entry: HidDevice) -> bool:
    return (
        entry.usage_page == 0xFFC1
        and entry.usage == 1
        and entry.input_len == 64
        and entry.output_len == 64
        and "mi_04" in entry.path.lower()
    )


def parse_apple_magic_reply(buf: bytes) -> int | None:
    if len(buf) >= 3 and buf[0] == 0x90 and buf[2] <= 100:
        return buf[2]
    if len(buf) >= 2 and buf[0] == 0x47 and buf[1] <= 100:
        return buf[1]
    return None


def parse_nuphy_reply(buf: bytes) -> tuple[int, ChargeStatus] | None:
    if len(buf) < 4 or buf[0] not in {0x05, 0xF7, 0x83}:
        return None
    percent = buf[2]
    if percent > 100 or not any(buf):
        return None
    charging = len(buf) > 3 and buf[3] == 1
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_keychron_kb_reply(buf: bytes) -> tuple[int, ChargeStatus] | None:
    return parse_keychron_mouse_reply(buf) or parse_yichip_3151_reply(buf)


def is_keychron_mouse_name(name: str) -> bool:
    lowered = name.lower()
    return any(
        word in lowered
        for word in (
            "mouse",
            "m1",
            "m2",
            "m3",
            "m4",
            "m5",
            "m6",
            "m7",
            "lemokey",
        )
    )


def poll_endgame_gear(device: HidDevice, transport) -> DeviceBattery | None:
    if device.feature_len < 17:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 64)
    has_report_id = device.feature_len >= 65
    offset = 1 if has_report_id else 0
    request = bytearray(length)
    request[offset] = 0xA1
    request[offset + 1] = 0xB4
    if not handle.set_feature(bytes(request)):
        return None
    time.sleep(0.2)
    reply = bytearray(length)
    for attempt in range(2):
        if handle.get_feature(reply):
            parsed = parse_endgame_gear_reply(bytes(reply))
            if parsed is not None:
                name = device.product.strip() or "Endgame Gear Wireless Mouse"
                return DeviceBattery.create(
                    device.stable_id(f"endgame:{device.pid:04x}"),
                    name,
                    DeviceKind.Mouse,
                    ConnectionType.Wireless24G,
                    parsed,
                    ChargeStatus.Discharging,
                    container_id=device.container_id,
                )
            status_index = offset + 1
            if attempt == 0 and reply[status_index] == 0x03:
                time.sleep(0.18)
                continue
        break
    return None


def poll_finalmouse(device: HidDevice, transport) -> DeviceBattery | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    request = bytearray(max(device.output_len, 64))
    request[0:3] = bytes([0x00, 0x05, 0x04])
    if not handle.write_overlapped(bytes(request), 150):
        return None
    reply = bytearray(max(device.input_len, 64))
    length = handle.read_overlapped(reply, 180)
    if length is None:
        return None
    percent = parse_finalmouse_voltage_reply(bytes(reply[:length]))
    if percent is None:
        return None
    is_wired = device.pid == 0x0102 or "wired" in device.product.lower()
    name = device.product.strip() or "Finalmouse UltralightX"
    return DeviceBattery.create(
        device.stable_id(f"finalmouse:{device.pid:04x}"),
        name,
        DeviceKind.Mouse,
        ConnectionType.Usb if is_wired else ConnectionType.Wireless24G,
        percent,
        ChargeStatus.Charging if is_wired else ChargeStatus.Discharging,
        container_id=device.container_id,
    )


def parse_ajazz_8k_reply(buf: bytes) -> tuple[int, ChargeStatus] | None:
    if len(buf) < 8 or buf[0] != 0x05:
        return None
    percent = buf[3]
    if 1 <= percent <= 100:
        return percent, ChargeStatus.Unknown
    return None


def poll_ajazz_8k_receiver(device: HidDevice, transport) -> DeviceBattery | None:
    if (device.usage_page, device.usage) != (0xFFFF, 0x0002) or device.feature_len < 8:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 8)
    wake = bytearray(length)
    wake[0] = 0xF7
    handle.set_feature(bytes(wake))
    reply = bytearray(length)
    reply[0] = 0x05
    if not handle.get_feature(reply):
        return None
    parsed = parse_ajazz_8k_reply(bytes(reply))
    if parsed is None:
        return None
    name = device.product.strip() or "AJAZZ Wireless Mouse"
    return DeviceBattery.create(
        device.stable_id(f"ajazz8k:{device.pid:04x}"),
        name,
        DeviceKind.Mouse,
        ConnectionType.Wireless24G,
        parsed[0],
        parsed[1],
        container_id=device.container_id,
    )


def poll_yichip_3151(device: HidDevice, transport) -> DeviceBattery | None:
    if device.feature_len < 8:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 8)
    for report_id in (0xF7, 0x83):
        reply = bytearray(length)
        reply[0] = report_id
        if handle.get_feature(reply):
            parsed = parse_yichip_3151_reply(bytes(reply))
            if parsed is not None:
                name = device.product.strip() or "Akko / MonsGeek Wireless"
                return DeviceBattery.create(
                    device.stable_id(f"yichip:{device.pid:04x}"),
                    name,
                    DeviceKind.Keyboard,
                    ConnectionType.Wireless24G,
                    parsed[0],
                    parsed[1],
                    container_id=device.container_id,
                )
    return None


def poll_keychron_mouse(device: HidDevice, transport, eight_k: ConnectionType | None) -> DeviceBattery | None:
    handle = transport.open_rw_overlapped(device)
    request = bytearray(max(device.output_len, 64))
    request[:2] = bytes([0xB3, 0x06])
    reply = bytearray(max(device.input_len, 64))
    if eight_k is not None:
        percent = oem.interrupt_query(
            handle,
            request,
            reply,
            500,
            parse_keychron_8k_mouse_reply,
        )
        if percent is None:
            return None
        status = ChargeStatus.Unknown
    else:
        handle.flush_queue()
        if not handle.write_overlapped(bytes(request), 150):
            return None
        length = handle.read_overlapped(reply, 180)
        if length is None:
            return None
        parsed = parse_keychron_mouse_reply(bytes(reply[:length]))
        if parsed is None:
            return None
        percent, status = parsed
    if device.pid == 0xD048:
        name = "Keychron M5 8K"
    elif device.pid == 0xD049:
        name = "Keychron M6 8K"
    elif device.pid == 0xD028:
        name = "Keychron Ultra-Link 8K"
    else:
        name = device.product.strip() or "Keychron Wireless Mouse"
    return DeviceBattery.create(
        device.stable_id(f"keychron:{device.pid:04x}"),
        name,
        DeviceKind.Mouse,
        eight_k or ConnectionType.Wireless24G,
        percent,
        status,
        container_id=device.container_id,
    )


def poll_apple_magic(device: HidDevice, transport) -> DeviceBattery | None:
    if device.feature_len < 2:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 4)
    for report_id in (0x90, 0x47):
        reply = bytearray(length)
        reply[0] = report_id
        if handle.get_feature(reply):
            percent = parse_apple_magic_reply(bytes(reply))
            if percent is not None:
                lowered = device.product.lower()
                kind = DeviceKind.Keyboard if "keyboard" in lowered else DeviceKind.Mouse
                name = device.product.strip() or "Apple Magic Device"
                return DeviceBattery.create(
                    device.stable_id(f"apple:{device.pid:04x}"),
                    name,
                    kind,
                    ConnectionType.Bluetooth,
                    percent,
                    ChargeStatus.Discharging,
                    container_id=device.container_id,
                )
    return None


def poll_nuphy(device: HidDevice, transport) -> DeviceBattery | None:
    if device.feature_len < 4:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 8)
    for report_id in (0x05, 0xF7, 0x83):
        reply = bytearray(length)
        reply[0] = report_id
        if handle.get_feature(reply):
            parsed = parse_nuphy_reply(bytes(reply))
            if parsed is not None:
                name = device.product.strip() or "NuPhy Wireless Keyboard"
                return DeviceBattery.create(
                    device.stable_id(f"nuphy:{device.pid:04x}"),
                    name,
                    DeviceKind.Keyboard,
                    ConnectionType.Wireless24G,
                    parsed[0],
                    parsed[1],
                    container_id=device.container_id,
                )
    return None


def poll_keychron_kb(device: HidDevice, transport) -> DeviceBattery | None:
    if device.feature_len < 8:
        return None
    handle = transport.open_feature(device)
    length = max(device.feature_len, 8)
    for report_id in (0xF7, 0x83):
        reply = bytearray(length)
        reply[0] = report_id
        if handle.get_feature(reply):
            parsed = parse_keychron_kb_reply(bytes(reply))
            if parsed is not None:
                name = device.product.strip() or "Keychron Wireless Keyboard"
                return DeviceBattery.create(
                    device.stable_id(f"keychron-kb:{device.pid:04x}"),
                    name,
                    DeviceKind.Keyboard,
                    ConnectionType.Wireless24G,
                    parsed[0],
                    parsed[1],
                    container_id=device.container_id,
                )
    return None


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {device.container_id for device in existing if device.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    for device in hid:
        if sonix._matches(device):
            continue
        if device.container_id in claimed:
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        item = None
        if device.vid == VID_ENDGAME_GEAR and device.usage_page in {0xFF01, 0xFF02}:
            item = poll_endgame_gear(device, transport)
        elif device.vid == VID_FINALMOUSE and device.usage_page == 0xFF00 and device.usage == 0x0001:
            item = poll_finalmouse(device, transport)
        elif device.vid == VID_YICHIP_AKKO:
            if device.pid == 0x5007:
                item = poll_ajazz_8k_receiver(device, transport)
            else:
                item = poll_yichip_3151(device, transport)
        elif device.vid == VID_KEYCHRON:
            connection = keychron_8k_connection(device.pid)
            if connection is not None and is_keychron_8k_collection(device):
                item = poll_keychron_mouse(device, transport, connection)
            elif connection is None and device.usage_page >= 0xFF00:
                if is_keychron_mouse_name(device.product):
                    item = poll_keychron_mouse(device, transport, None)
                else:
                    item = poll_keychron_kb(device, transport)
        elif device.vid in {VID_APPLE_USB, VID_APPLE_BT} and (
            device.usage_page >= 0xFF00 or device.feature_len >= 2
        ):
            item = poll_apple_magic(device, transport)
        elif device.vid == VID_NUPHY and device.usage_page >= 0xFF00:
            item = poll_nuphy(device, transport)
        if item is not None:
            seen.add(key)
            result.append(item)
    return result