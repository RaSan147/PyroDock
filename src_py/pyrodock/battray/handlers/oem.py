from __future__ import annotations

import time
from collections.abc import Callable

from ..hid import HidChannel, HidDevice
from ..model import (
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
)
from . import (
    _read_areson,
    _read_attack_shark,
    _read_bitmouse,
    _read_cherry,
    _read_fractal,
    _read_hyperx_mouse,
    _read_inphic,
    _read_mousepix,
    _read_nzxt,
    _read_pulsar_b4,
    _read_pulsar_feinmann,
    _read_pulse_explore,
    _read_raigor,
    _read_retro87,
    _read_roccat,
)

Reader = Callable[
    [HidDevice, HidChannel, list[HidDevice]],
    tuple[int | None, ChargeStatus] | None,
]


def _read_blk(
    channel: HidChannel, protocol: str
) -> tuple[int | None, ChargeStatus] | None:
    query = bytearray(64)
    query[0:3] = b"\x55\x65\x01"
    if not channel.write_overlapped(bytes(query), 200):
        return None
    reply = bytearray(64)
    length = channel.read_overlapped(reply, 550)
    if length is None or length < 4 or reply[0] != 0x55 or reply[1] != 0x65:
        return None
    level, state = reply[2], reply[3]
    if protocol == "DarkProject" and level == 1 and 1 <= state <= 100:
        return state, ChargeStatus.Unknown
    if protocol in {"Blk", "XiberiaK05S"} and state == 0x1A:
        return None, ChargeStatus.Sleeping
    if level > 100:
        return None
    if protocol in {"Xiberia", "XiberiaK05S"} and state == 0 and level > 1:
        return level, ChargeStatus.Charging
    if protocol in {"Blk", "Xiberia", "XiberiaK05S", "Aula"} and state == 2:
        return level, ChargeStatus.Discharging
    if protocol == "Aula" and state == 0 and level > 1:
        return level, ChargeStatus.Full if level == 100 else ChargeStatus.Charging
    if protocol == "Blk" and state == 3:
        return level, ChargeStatus.Charging
    if protocol in {"Blk", "XiberiaK05S"} and state == 4:
        return level, ChargeStatus.Full
    return None


def _read_rainy75(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(64)
    request[0:5] = bytes([4, 0, 0, 0x1A, 6])
    deadline = time.monotonic() + 5.4
    while time.monotonic() < deadline:
        if not channel.write_overlapped(bytes(request), 150):
            return None
        reply = bytearray(64)
        length = channel.read_overlapped(reply, 150)
        if length is None or length != 64:
            time.sleep(0.02)
            continue
        if reply[0:8] != bytes([4, 0, 0, 0x1A, 6, 0, 0, 0]) or reply[9] > 1:
            continue
        percent, charge = reply[8], reply[9]
        if percent > 100 or charge > 1:
            continue
        return percent, (
            ChargeStatus.Discharging
            if charge == 0
            else ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
        )
    return None


def _read_xiberia(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    return _read_blk(channel, "Xiberia")


def _read_xiberia_k05s(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    return _read_blk(channel, "XiberiaK05S")


def _read_dark_project(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    return _read_blk(channel, "DarkProject")


def _read_8bitdo_input(
    channel: HidChannel, minimum: int
) -> tuple[int | None, ChargeStatus] | None:
    reply = bytearray(128)
    length = channel.read_overlapped(reply, 430)
    if length is None or length < minimum or reply[0] not in (1, 4):
        return None
    value = reply[14]
    level = value & 0x7F
    if level > 100:
        return None
    if value & 0x80 == 0:
        status = ChargeStatus.Discharging
    elif level == 100:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Charging
    return level, status


def _read_8bitdo(
    device: HidDevice, channel: HidChannel, devices: list[HidDevice]
) -> tuple[int | None, ChargeStatus] | None:
    if device.usage_page == 1 and device.usage == 5:
        minimum = 34 if device.pid == 0x6012 else 15
        if not 15 <= minimum <= 128 or device.input_len < minimum:
            return None
        result = _read_8bitdo_input(channel, minimum)
        if result is None:
            return None
        percent, status = result
        return percent, status
    if device.pid != 0x310B or device.usage != 1 or device.usage_page not in (0xFF7A, 0xFFA0):
        return None
    if (device.input_len, device.output_len) != (64, 64):
        return None

    def query(command: int, count: int) -> int | None:
        request = bytearray(64)
        request[0:4] = bytes([0x81, 4, command, 1])
        if command == 0x21:
            request[6] = 6
        if not channel.write_overlapped(bytes(request), 200):
            return None
        reply = bytearray(64)
        length = channel.read_overlapped(reply, 380)
        if length is None or length != 64:
            return None
        if reply[0:7] != bytes([2, 4, 4, 0, 0, 1, count]):
            return None
        return reply[18]

    percent = query(0x20, 1)
    if percent == 0:
        return None, ChargeStatus.Disconnected
    if percent != 1:
        return None
    value = query(0x21, 6)
    if value is None or not 0 < value <= 100:
        return None
    return value, ChargeStatus.Unknown


def _flydigi_payload(frame: bytes, command: int) -> bytes | None:
    payload = frame[1:] if frame[:2] in (b"\x00\x5A", b"\x04\x5A") else frame
    if payload[:3] != bytes([0x5A, 0xA5, command]):
        return None
    return payload


def _read_flydigi(
    device: HidDevice, channel: HidChannel, devices: list[HidDevice]
) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(64)
    reply = bytearray(64)
    request[0:6] = bytes([0, 0x5A, 0xA5, 7, 0, 0])

    def wait(timeout: int, predicate: Callable[[bytes], bool]) -> bool:
        if not channel.write_overlapped(bytes(request), timeout):
            return False
        length = channel.read_overlapped(reply, timeout)
        return length is not None and predicate(bytes(reply[:length]))

    if not wait(400, lambda frame: _flydigi_payload(frame, 7) is not None and _flydigi_payload(frame, 7)[3:5] == bytes([1, 0])):
        return None
    modern = True
    request[3:5] = bytes([1, 2])
    if not wait(650, lambda frame: _flydigi_payload(frame, 1) is not None):
        return None
    payload = _flydigi_payload(bytes(reply[: len(reply)]), 1)
    if payload is None or len(payload) < 12:
        return None
    model = payload[5]
    max_value = {
        (0x2401, 130): 5,
        (0x2501, 128): 5,
        (0x2501, 129): 5,
        (0x2501, 133): 5,
        (0x2501, 134): 5,
        (0x2501, 135): 5,
        (0x2502, 149): 10,
        (0x2502, 150): 10,
        (0x2502, 152): 10,
    }.get((device.pid, model))
    if max_value is None:
        return None
    level = payload[11] & 0x0F
    if level > max_value:
        return None
    if (modern, payload[6]) not in {(True, 1), (False, 2), (True, 0), (False, 1)}:
        return None
    nibble = payload[11] >> 4
    if nibble == 0:
        status = ChargeStatus.Discharging
    elif nibble == 1:
        status = ChargeStatus.Charging
    elif nibble == 2:
        return 100, ChargeStatus.Full
    else:
        return None
    return level * (100 // max_value), status


def _read_mchose_ax5(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(65)
    request[0] = 0x11
    request[1:21] = b"\xff" * 20
    request[1] = 0xF9
    for _ in range(3):
        if not channel.set_feature(bytes(request)):
            return None
        time.sleep(0.12)
        reply = bytearray(65)
        reply[0] = 0x11
        if channel.get_feature(reply):
            parsed = _parse_mchose_ax5(bytes(reply))
            if parsed is not None:
                return parsed
    return None


def _parse_mchose_ax5(reply: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(reply) != 65 or reply[0:2] != bytes([0x11, 0xF9]):
        return None
    vid = (~reply[2] & 0xFF) | ((~reply[3] & 0xFF) << 8)
    pid = (~reply[4] & 0xFF) | ((~reply[5] & 0xFF) << 8)
    flags = ~reply[10] & 0xFF
    percent = ~reply[11] & 0xFF
    charge = ~reply[12] & 0xFF
    if vid not in {0x5253, 0x3837} or pid == 0 or flags & 0x0F != 9 or percent > 100 or charge > 1:
        return None
    return percent, (
        ChargeStatus.Discharging
        if charge == 0
        else ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    )


def _connection(device: HidDevice) -> ConnectionType:
    path = device.path.lower()
    product = device.product.lower()
    if "bt" in path or "bth" in path or "00001124" in path:
        return ConnectionType.Bluetooth
    if "receiver" in product or "dongle" in product or "2.4g" in product:
        return ConnectionType.Wireless24G
    return ConnectionType.Usb


def _profile(
    device: HidDevice,
) -> tuple[str, DeviceKind, ConnectionType, Reader] | None:
    vid, pid = device.vid, device.pid
    product = device.product.lower()
    path = device.path.lower()
    receiver = _connection(device) == ConnectionType.Wireless24G

    def interrupt(page: int, usage: int, size: int) -> bool:
        return (device.usage_page, device.usage, device.input_len, device.output_len) == (
            page,
            usage,
            size,
            size,
        )

    if (vid, pid) == (0x320F, 0x5088) and "wireless gaming keyboard" in product and "mi_02" in path:
        return "Rainy75", DeviceKind.Keyboard, ConnectionType.Wireless24G, lambda d, c, e: _read_rainy75(c)
    if (vid, pid) == (0x36F9, 0xC001) and "k05s" in product and "mi_00" in path:
        return "XiberiaK05S", DeviceKind.Headset, ConnectionType.Wireless24G, lambda d, c, e: _read_xiberia_k05s(c)
    if (vid, pid) in {(0x36F9, 0xC001), (0x36F9, 0xC002)}:
        return "Xiberia", DeviceKind.Headset, ConnectionType.Wireless24G, lambda d, c, e: _read_xiberia(c)
    if (vid, pid) in {
        (0x2DC8, 0x1026),
        (0x2DC8, 0x1027),
        (0x2DC8, 0x1029),
        (0x2DC8, 0x102A),
        (0x2DC8, 0x1019),
        (0x2DC8, 0x105E),
        (0x2DC8, 0x108D),
    }:
        return "MousePix", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_mousepix(c, 0, receiver)
    if (vid, pid) == (0x2DC8, 0x2028) or (
        (vid, pid) == (0x2DC8, 0x202E) and "retro 87" in product
    ):
        return "Retro87", DeviceKind.Keyboard, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_retro87(c, receiver)
    if (vid, pid) == (0x1D57, 0xFA60):
        return "AttackSharkX11", DeviceKind.Mouse, ConnectionType.Wireless24G, lambda d, c, e: _read_attack_shark(c)
    if (vid, pid) == (0x1D57, 0xFA65):
        return "Inphic", DeviceKind.Mouse, ConnectionType.Wireless24G, lambda d, c, e: _read_inphic(c)[1:]
    if (vid, pid) == (0x25A7, 0xFA07) or (vid, pid) == (0x25A7, 0xFA08):
        return "Areson", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_areson(d, e, c)
    if (vid, pid) == (0x3710, 0x5405):
        return "PulsarB4", DeviceKind.Mouse, ConnectionType.Wireless24G, lambda d, c, e: _read_pulsar_b4(c)
    if (vid, pid) == (0x3710, 0x5404) and "mi_03" in path:
        return "PulsarFeinmann", DeviceKind.Mouse, ConnectionType.Wireless24G, lambda d, c, e: _read_pulsar_feinmann(c)
    if (vid, pid) == (0x054C, 0x0ECC):
        return "PulseExplore", DeviceKind.Headset, ConnectionType.Wireless24G, lambda d, c, e: _read_pulse_explore(c, d.feature_len)
    if (vid, pid) in {
        (0x03F0, 0x028E),
        (0x03F0, 0x048E),
        (0x03F0, 0x0AB5),
        (0x03F0, 0x0F98),
        (0x03F0, 0x0D97),
    }:
        protocol = "Haste2" if pid in {0x0AB5, 0x0F98} else "Dart" if pid == 0x16E1 else "HasteOriginal"
        return protocol, DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_hyperx_mouse(c, protocol, receiver)
    if (vid, pid) in {(0x373B, 0x1216), (0x373B, 0x124C), (0x373B, 0x1155)}:
        return "Bitmouse", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_bitmouse(c, pid not in {0x1216, 0x124C}, receiver)
    if (vid, pid) == (0x36BC, 0x2001):
        return "Fractal", DeviceKind.Headset, ConnectionType.Usb, lambda d, c, e: _read_fractal(c, False)
    if (vid, pid) == (0x046A, 0x00EA):
        return "Cherry", DeviceKind.Keyboard, ConnectionType.Wireless24G, lambda d, c, e: _read_cherry(c)
    if (vid, pid) == (0x1E7D, 0x3A3F):
        return "RoccatSyn", DeviceKind.Headset, ConnectionType.Wireless24G, lambda d, c, e: _read_roccat(c, True)
    if (vid, pid) in {(0x1E7D, 0x2C8E), (0x1E7D, 0x2C92)}:
        return "RoccatKone", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_roccat(c, False)
    if (vid, pid) in {(0x1E71, 0x2101), (0x1E71, 0x2129)}:
        return "NZXT", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_nzxt(d, c)
    if (vid, pid) == (0x32C2, 0x0064) or (vid, pid) == (0x32C2, 0x0066):
        return "Raigor", DeviceKind.Mouse, ConnectionType.Wireless24G, lambda d, c, e: _read_raigor(c)
    if (vid, pid) in {(0x372E, 0x1019), (0x372E, 0x102A)}:
        return "RoyalKludge", DeviceKind.Mouse, ConnectionType.Wireless24G if receiver else ConnectionType.Usb, lambda d, c, e: _read_mousepix(c, 2, receiver)
    if (vid, pid) == (0x10D6, 0xB011):
        return "DarkProject", DeviceKind.Headset, ConnectionType.Wireless24G, lambda d, c, e: _read_dark_project(c)
    if (vid, pid) == (0x5253, 0x1020):
        return "MchoseAx5", DeviceKind.Mouse, ConnectionType.Usb, lambda d, c, e: _read_mchose_ax5(c)
    return None


def poll(
    hid: list[HidDevice],
    existing: list[DeviceBattery],
    transport,
) -> list[DeviceBattery]:
    claimed = {
        device.container_id
        for device in existing
        if device.container_id and not device.id.startswith("bt:")
    }
    result: list[DeviceBattery] = []
    for device in hid:
        if device.container_id in claimed:
            continue
        profile = _profile(device)
        if profile is None:
            continue
        name, kind, connection, reader = profile
        if name == "Inphic":
            handle = transport.open_read(device)
            parsed = reader(device, handle, hid)
        elif name == "MchoseAx5":
            handle = transport.open_feature(device)
            parsed = reader(device, handle, hid)
        else:
            handle = transport.open_rw_overlapped(device)
            parsed = reader(device, handle, hid)
        if parsed is None:
            continue
        percent, status = parsed
        if isinstance(status, ConnectionType):
            continue
        result.append(
            DeviceBattery.create(
                device.stable_id(f"oem:{device.vid:04x}:{device.pid:04x}"),
                name,
                kind,
                connection,
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result