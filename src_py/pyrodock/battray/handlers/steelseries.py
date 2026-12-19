from __future__ import annotations

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

STEELSERIES_VID = 0x1038

N_PERCENT = 1
N_DISCRETE = 2
N_5 = 3
N_LEGACY = 4


class _Protocol:
    def __init__(self, kind: int, discrete: bool = False, nova5: bool = False):
        self.kind = kind
        self.discrete = discrete
        self.nova5 = nova5


_HEADSET_PROTOCOLS = {
    0x227E: _Protocol(N_PERCENT),
    0x22A1: _Protocol(N_PERCENT),
    0x2258: _Protocol(N_PERCENT),
    0x229E: _Protocol(N_PERCENT),
    0x22AD: _Protocol(N_PERCENT),
    0x22A9: _Protocol(N_PERCENT),
    0x22A5: _Protocol(N_PERCENT),
    0x22A7: _Protocol(N_PERCENT),
    0x22AB: _Protocol(N_PERCENT),
    0x12E0: _Protocol(N_DISCRETE, discrete=True),
    0x12E5: _Protocol(N_DISCRETE, discrete=True),
    0x2232: _Protocol(N_5, nova5=True),
    0x2253: _Protocol(N_5, nova5=True),
    0x22A3: _Protocol(N_PERCENT),
    0x2202: _Protocol(N_DISCRETE, discrete=True),
    0x2206: _Protocol(N_DISCRETE, discrete=True),
    0x220A: _Protocol(N_DISCRETE, discrete=True),
    0x223A: _Protocol(N_DISCRETE, discrete=True),
    0x227A: _Protocol(N_DISCRETE, discrete=True),
    0x22A4: _Protocol(N_DISCRETE, discrete=True),
    0x1260: _Protocol(N_LEGACY),
    0x12AD: _Protocol(N_LEGACY),
    0x12B3: _Protocol(N_LEGACY),
    0x12C2: _Protocol(N_LEGACY),
    0x12D7: _Protocol(N_DISCRETE, discrete=True),
    0x220E: _Protocol(N_DISCRETE, discrete=True),
}

_MOUSE_PROTOCOLS = {
    0x1838: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x183A: (0x92, "mi_03", ConnectionType.Usb),
    0x1878: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x187A: (0x92, "mi_03", ConnectionType.Usb),
    0x1852: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x1854: (0x92, "mi_03", ConnectionType.Usb),
    0x185C: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x185E: (0x92, "mi_03", ConnectionType.Usb),
    0x1860: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x1862: (0x92, "mi_03", ConnectionType.Usb),
    0x1858: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x185A: (0x92, "mi_03", ConnectionType.Usb),
    0x1874: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x1876: (0x92, "mi_03", ConnectionType.Usb),
    0x1840: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x1842: (0x92, "mi_03", ConnectionType.Usb),
    0x1848: (0xD2, "mi_03", ConnectionType.Wireless24G),
    0x184A: (0x92, "mi_03", ConnectionType.Usb),
    0x1830: (None, "mi_03", ConnectionType.Wireless24G),
    0x1872: (None, "mi_03", ConnectionType.Wireless24G),
    0x1726: (None, "mi_00", ConnectionType.Wireless24G),
    0x172B: (None, "mi_00", ConnectionType.Usb),
}


def _nova_status(packet: bytes, discrete: bool) -> tuple[int | None, ChargeStatus] | None:
    if len(packet) < 5 or packet[1] != 0xB0:
        return None
    raw = packet[3]
    state = packet[4]
    if state == 0x00:
        return None, ChargeStatus.Sleeping
    percent = min(raw, 4) * 25 if discrete else min(raw, 100)
    if state in {0x01, 0x02}:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _nova5_status(packet: bytes) -> tuple[int | None, ChargeStatus] | None:
    payload = packet[1:] if packet[:1] == b"\x00" else packet
    if len(payload) < 16 or payload[0] != 0xB0:
        return None
    if payload[1] == 0x02:
        return None, ChargeStatus.Disconnected
    percent = payload[3]
    if percent > 100:
        return None
    status = (
        ChargeStatus.Full
        if payload[4] == 1 and percent == 100
        else ChargeStatus.Charging
        if payload[4] == 1
        else ChargeStatus.Discharging
    )
    return percent, status


def _nova_poll(device: HidDevice, protocol: _Protocol, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    in_len = max(device.input_len, 65)
    out_len = max(device.output_len, 65)
    drain = bytearray(in_len)
    for _ in range(4):
        if handle.read_overlapped(drain, 15) is None:
            break
    request = bytearray(out_len)
    request[0] = 0x00
    request[1] = 0xB0
    if not handle.write_overlapped(bytes(request), 350):
        return None
    reply = bytearray(in_len)
    for _ in range(6):
        length = handle.read_overlapped(reply, 350)
        if length is None:
            break
        packet = bytes(reply[:length])
        parsed = _nova5_status(packet) if protocol.nova5 else _nova_status(packet, protocol.discrete)
        if parsed is not None:
            return parsed
    return None


def _legacy_poll(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    request = bytearray(max(device.output_len, 32))
    request[0] = 0x06
    request[1] = 0x18
    if not handle.write_overlapped(bytes(request), 300):
        return None
    reply = bytearray(max(device.input_len, 32))
    length = handle.read_overlapped(reply, 350)
    if length is None or length < 4:
        return None
    percent = min(reply[3], 100)
    if percent == 0:
        return None, ChargeStatus.Sleeping
    return percent, ChargeStatus.Discharging


def _parse_quantum(packet: bytes, expected: int) -> tuple[int | None, ChargeStatus] | None:
    if len(packet) >= 3 and packet[0] == 0x00 and packet[1] == expected:
        raw = packet[2]
    elif len(packet) >= 2 and packet[0] == expected:
        raw = packet[1]
    else:
        return None
    charging = bool(raw & 0x80)
    step = raw & 0x7F
    if step == 0:
        return None, ChargeStatus.Sleeping
    if step > 21:
        return None
    percent = min((step - 1) * 5, 100)
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _parse_rival(packet: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(packet) >= 4 and packet[0] == 0x00:
        level, charging = packet[1], packet[3] != 0
    elif len(packet) >= 3:
        level, charging = packet[0], packet[2] != 0
    else:
        return None
    if level > 100:
        return None
    if level == 0 and not charging:
        return None, ChargeStatus.Sleeping
    if charging:
        status = ChargeStatus.Full if level >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return level, status


def _mouse_poll(device: HidDevice, command: int | None, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    if device.output_len < 3 or device.input_len < 3:
        return None
    request = bytearray(device.output_len)
    if command is None:
        request[0] = 0x00
        request[1] = 0xAA
        request[2] = 0x01
    else:
        request[0] = 0x00
        request[1] = command
    if not handle.write_overlapped(bytes(request), 300):
        return None
    reply = bytearray(device.input_len)
    for _ in range(5):
        length = handle.read_overlapped(reply, 300)
        if length is None:
            break
        packet = bytes(reply[:length])
        parsed = (
            _parse_rival(packet)
            if command is None
            else _parse_quantum(packet, command)
        )
        if parsed is not None:
            return parsed
    return None


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    result: list[DeviceBattery] = []
    for device in hid:
        if device.vid != STEELSERIES_VID:
            continue
        if device.container_id in claimed:
            continue
        if device.pid in _MOUSE_PROTOCOLS:
            command, endpoint, connection = _MOUSE_PROTOCOLS[device.pid]
            path = device.path.lower()
            if endpoint not in path or device.output_len < 32 or device.input_len < 32:
                continue
            name = device.product or f"SteelSeries Mouse ({device.pid:04X})"
            parsed = _mouse_poll(device, command, transport)
            if parsed is None:
                if connection == ConnectionType.Wireless24G:
                    result.append(
                        DeviceBattery.create(
                            device.stable_id(f"steelseries:{device.pid:04x}"),
                            name,
                            DeviceKind.Mouse,
                            connection,
                            None,
                            ChargeStatus.Sleeping,
                            container_id=device.container_id,
                        )
                    )
                continue
            percent, status = parsed
            result.append(
                DeviceBattery.create(
                    device.stable_id(f"steelseries:{device.pid:04x}"),
                    name,
                    DeviceKind.Mouse,
                    connection,
                    percent,
                    status,
                    container_id=device.container_id,
                )
            )
            continue

        protocol = _HEADSET_PROTOCOLS.get(device.pid)
        if protocol is None:
            if device.usage_page == 0xFFC0 and device.usage == 0x0001 and device.input_len >= 64:
                protocol = _Protocol(N_PERCENT)
            else:
                continue
        if protocol.nova5 and "mi_03" not in device.path.lower():
            continue
        if protocol.kind == N_LEGACY and device.usage_page != 0xFF43:
            continue
        if protocol.kind != N_LEGACY and device.usage_page != 0xFFC0:
            continue
        name = device.product or f"SteelSeries Headset ({device.pid:04X})"
        parsed = (
            _nova_poll(device, protocol, transport)
            if protocol.kind != N_LEGACY
            else _legacy_poll(device, transport)
        )
        if parsed is None:
            continue
        percent, status = parsed
        result.append(
            DeviceBattery.create(
                device.stable_id(f"steelseries:{device.pid:04x}"),
                name,
                DeviceKind.Headset,
                ConnectionType.Wireless24G,
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result