from __future__ import annotations

from collections.abc import Callable

from ..hid import HidChannel, HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind


def _reading(
    device: HidDevice,
    name: str,
    kind: DeviceKind,
    connection: ConnectionType,
    percent: int | None,
    status: ChargeStatus,
) -> DeviceBattery:
    return DeviceBattery.create(
        device.stable_id(f"{name}:{device.vid:04x}:{device.pid:04x}"),
        name,
        kind,
        connection,
        percent,
        status,
        container_id=device.container_id,
    )


def _claim(devices: list[DeviceBattery], device: HidDevice) -> bool:
    for existing in devices:
        if existing.container_id and existing.container_id == device.container_id:
            return True
    return False


Handler = Callable[[object, list[HidDevice], list[DeviceBattery]], list[DeviceBattery]]


def _read_blk(channel: HidChannel, protocol: str) -> tuple[int | None, ChargeStatus] | None:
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
        return level, ChargeStatus.Charging if level < 100 else ChargeStatus.Full
    if protocol == "Blk" and state == 3:
        return level, ChargeStatus.Charging
    if protocol in {"Blk", "XiberiaK05S"} and state == 4:
        return level, ChargeStatus.Full
    return None


def _read_maxwell(channel: HidChannel, wired: bool) -> tuple[int | None, ChargeStatus] | None:
    query = bytearray(62)
    query[0:9] = bytes([6, 7, 0x80, 5, 0x5A, 3, 0, 0xD6, 0x0C])
    if not channel.write_overlapped(bytes(query), 200):
        return None
    import time

    for _ in range(8):
        time.sleep(0.06)
        reply = bytearray(62)
        reply[0] = 7
        if channel.get_feature(reply):
            fresh = bytes(reply[9:])
            match = _find_window(fresh, bytes([5, 0x5D, 5, 0, 0xD6, 0x0C, 0, 0]))
            if match is not None:
                percent = match[8]
                if percent <= 100:
                    return percent, (ChargeStatus.Charging if wired else ChargeStatus.Unknown)
    return None


def _find_window(data: bytes, prefix: bytes) -> bytes | None:
    for index in range(len(data) - len(prefix) + 1):
        if data[index : index + len(prefix)] == prefix:
            return data[index : index + 9]
    return None


def _read_vaxee(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    def query(command: int) -> int | None:
        request = bytearray(64)
        request[0:5] = bytes([0x0E, 0xA5, command, 1, 1])
        if not channel.set_feature(bytes(request)):
            return None
        reply = bytearray(64)
        if not channel.get_feature(reply):
            return None
        if reply[0:6] != bytes([0x0E, 0xA5, command, 0, 1]):
            return None
        return reply[5]

    level = query(0x0B)
    if level is None:
        level = query(0x0B)
    if level is None or level > 20:
        return None
    level *= 5
    charge_state = query(0x10)
    if charge_state is None:
        return level, ChargeStatus.Unknown
    status = ChargeStatus.Discharging if charge_state == 0 else (
        ChargeStatus.Full if level == 100 else ChargeStatus.Charging
    )
    return level, status


def _read_mousepix(
    channel: HidChannel, sequence: int, receiver: bool
) -> tuple[int | None, ChargeStatus] | None:
    def query(command: int, page: int) -> int | None:
        request = bytearray(64)
        request[0:7] = bytes([3, 0, 0x50, 0, sequence, command, page])
        request[1] = sum(request[2:7]) & 0xFF
        if not channel.set_feature(bytes(request)):
            return None
        reply = bytearray(64)
        if not channel.get_feature(reply):
            return None
        if reply[0:7] != bytes([3, 0x50, 0, 0, sequence, 0, 0]):
            return None
        return reply[6]

    if receiver:
        state = query(0x47, 0)
        if state == 0:
            return None, ChargeStatus.Disconnected
        if state != 1:
            return None
    packed = query(0x4F, 0x81)
    if packed is None:
        return None
    level = packed & 0x7F
    if level > 100:
        return None
    status = (
        ChargeStatus.Full if level == 100 and packed & 0x80 else ChargeStatus.Charging
        if packed & 0x80
        else ChargeStatus.Discharging
    )
    return level, status


def _read_retro87(channel: HidChannel, receiver: bool) -> tuple[int | None, ChargeStatus] | None:
    def query(command: int, size: int) -> int | None:
        request = bytearray(64)
        request[0:3] = bytes([0x81, 4, command])
        if not channel.write_overlapped(bytes(request), 200):
            return None
        reply = bytearray(64)
        length = channel.read_overlapped(reply, 300)
        if length is None or length < 11 or reply[0] != 0x81:
            return None
        if reply[3] != command or reply[4] != size or len(reply) != 64:
            return None
        return reply[10]

    if receiver:
        state = query(0x0B, 1)
        if state == 0:
            return None, ChargeStatus.Disconnected
        if state != 1:
            return None
    level = query(0x0A, 6)
    return (level, ChargeStatus.Unknown) if level is not None and level <= 100 else None


def _crc16(data: bytes) -> int:
    value = 0xFFFF
    for byte in data:
        value ^= byte << 8
        for _ in range(8):
            value = (value << 1) ^ 0x1021 if value & 0x8000 else value << 1
            value &= 0xFFFF
    return value


def _read_darkrim(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(65)
    request[1:14] = bytes([0xFE, 3, 0x10, 0, 1, 0, 1, 2, 0, 1, 0, 0x9B, 0x15])
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(65)
    length = channel.read_overlapped(reply, 800)
    if length is None or length < 15 or reply[1] != 0xFE or reply[2] != 3:
        return None
    if reply[3] != 0x10 or reply[7] > 1 or reply[9] != 1 or reply[10] != 1:
        return None
    if _crc16(bytes(reply[1:13])) != int.from_bytes(reply[13:15], "big"):
        return None
    value = reply[11]
    level = value & 0x7F
    if level > 100:
        return None
    return level, (
        ChargeStatus.Full if level == 100 and value & 0x80 else ChargeStatus.Charging
        if value & 0x80
        else ChargeStatus.Discharging
    )


def _read_inphic(channel: HidChannel) -> tuple[str, int | None, ChargeStatus] | None:
    reply = bytearray(5)
    deadline = 8.7
    import time

    start = time.monotonic()
    previous = None
    while time.monotonic() - start < deadline:
        length = channel.read_overlapped(reply, 1000)
        if length is None or length < 5:
            time.sleep(0.01)
            continue
        if reply[0] != 3 or reply[2] != 0x41:
            continue
        model = reply[1]
        name = {0x73: "Inphic IN10R MAX", 0x74: "Inphic IN10 MAX"}.get(model)
        if name is None:
            continue
        level, state = reply[4], reply[3]
        if state == 1:
            status = ChargeStatus.Discharging
        elif state == 2 and level == 100:
            status = ChargeStatus.Full
        elif state == 3:
            status = ChargeStatus.Charging if level < 100 else ChargeStatus.Full
        else:
            continue
        reading = (level, status)
        if reading[0] != 100 or previous == reading:
            return name, reading[0], reading[1]
        previous = reading
    return None


def _read_attack_shark(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    reply = bytearray(5)
    deadline = 8.7
    import time

    start = time.monotonic()
    previous = None
    while time.monotonic() - start < deadline:
        length = channel.read_overlapped(reply, 1000)
        if length is None or length < 5:
            continue
        if reply[0] != 3 or reply[1] != 0x55 or reply[2] != 0x40:
            continue
        state, level = reply[3], reply[4]
        if state == 1:
            status = ChargeStatus.Discharging
        elif state == 2:
            status = ChargeStatus.Unknown
        elif state == 3:
            status = ChargeStatus.Charging
        else:
            continue
        reading = (level, status)
        if level > 100:
            continue
        if reading == previous:
            return reading
        previous = reading
    return None


def _read_areson(
    device: HidDevice, devices: list[HidDevice], channel: HidChannel
) -> tuple[int | None, ChargeStatus] | None:
    if not device.container_id:
        return None
    input_device = next(
        (
            item
            for item in devices
            if item.container_id == device.container_id
            and (item.vid, item.pid, item.usage_page, item.usage, item.input_len)
            == (device.vid, device.pid, 0xFF01, 0, 17)
            and "mi_01" in item.path.lower()
        ),
        None,
    )
    if input_device is None:
        return None
    query = bytearray(17)
    query[0:2] = bytes([8, 4])
    query[16] = 0x49
    if not channel.write_overlapped(bytes(query), 200):
        return None
    reply = bytearray(17)
    length = channel.read_overlapped(reply, 900)
    if length is None or length != 17 or reply[0] != 9 or reply[1] != 4:
        return None
    if sum(reply) != 0x55:
        return None
    level, charge = reply[6], reply[7]
    if level > 10 or charge > 1:
        return None
    percent = level * 10
    return percent, (
        ChargeStatus.Discharging if charge == 0 else (
            ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
        )
    )


def _read_gamesir(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(32)
    request[0:4] = bytes([7, 3, 0x0A, 1])
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(64)
    length = channel.read_overlapped(reply, 400)
    if length is None or length != 64 or reply[0] != 6 or reply[1] != 14 or reply[2] != 0x0A or reply[3] != 1:
        return None
    value = reply[13]
    if value == 0xFF:
        return None, ChargeStatus.Charging
    return min(value, 100), ChargeStatus.Discharging


def _read_machenike(
    channel: HidChannel, receiver: bool
) -> tuple[int | None, ChargeStatus] | None:
    query = bytearray(21)
    query[0:2] = bytes([0x51, 6])
    if not channel.set_feature(bytes(query)):
        return None
    reply = bytearray(21)
    if not channel.get_feature(reply):
        return None
    if reply[0] != 0x51 or reply[1] != 6:
        return None
    mode, level, charge = reply[10], reply[11], reply[12]
    if mode & 7 != int(receiver):
        return None
    if receiver and not mode & 8:
        return None, ChargeStatus.Sleeping
    if level > 100 or charge > 1:
        return None
    return level, (
        ChargeStatus.Discharging
        if charge == 0
        else ChargeStatus.Full if level == 100 else ChargeStatus.Charging
    )


def _read_rapoo(channel: HidChannel, receiver: bool) -> tuple[int | None, ChargeStatus] | None:
    reply = bytearray(64)
    length = channel.read_overlapped(reply, 400)
    if length is None or length < 9:
        return None
    mode, state, level = reply[1], reply[7], reply[8]
    if mode & 0x0F != int(receiver):
        return None
    if state == 1:
        return level, ChargeStatus.Discharging
    if state == 2:
        if not receiver and level <= 1:
            return None, ChargeStatus.Charging
        return level, (
            ChargeStatus.Full if level == 100 else ChargeStatus.Charging
        )
    return None


def _read_royuan(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(65)
    request[1] = 0xF7
    request[8] = 8
    if not channel.set_feature(bytes(request)):
        return None
    reply = bytearray(65)
    if not channel.get_feature(reply):
        return None
    if reply[0:2] != bytes([0, 1]) or not 1 <= reply[2] <= 100 or reply[6] != 1:
        return None
    return reply[2], ChargeStatus.Unknown


def _read_nzxt(device: HidDevice, channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(max(device.output_len, 1))
    offset = 1 if device.output_len == 65 else 0
    request[offset : offset + 5] = bytes([0x4E, 2, 0x81, 0, 0xB0])
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(device.input_len)
    length = channel.read_overlapped(reply, 550)
    if length is None:
        return None
    reply = bytes(reply[:length])
    if reply.startswith(b"\x00"):
        reply = reply[1:]
    if len(reply) < 23 or reply[0:3] != bytes([0x4E, 2, 0x97]):
        return None
    percent = int.from_bytes(reply[17:19], "little")
    if percent > 100:
        return None
    return percent, (
        ChargeStatus.Full if percent == 100 and reply[22] & 1 else ChargeStatus.Charging
        if reply[22] & 1
        else ChargeStatus.Discharging
    )


def _read_pulsar_b4(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(65)
    request[1] = 0xB4
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(65)
    length = channel.read_overlapped(reply, 700)
    if length is None:
        return None
    reply = bytes(reply[:length])
    if reply.startswith(b"\x00"):
        reply = reply[1:]
    if len(reply) < 8 or reply[0] != 0xB4 or reply[1] > 100 or reply[5] != 0x40 or reply[6] > 1:
        return None
    percent = reply[1]
    return percent, (
        ChargeStatus.Discharging
        if reply[6] == 0
        else ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    )


def _read_pulsar_feinmann(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(65)
    request[2:5] = bytes([8, 0x81, 1])
    request[63] = 0x8A
    if not channel.set_feature(bytes(request)):
        return None
    import time

    for _ in range(6):
        time.sleep(0.05)
        reply = bytearray(65)
        if not channel.get_feature(reply):
            continue
        if reply[0:5] == bytes([0, 1, 8, 0x81, 1]) and 1 <= reply[7] <= 100:
            return reply[7], ChargeStatus.Unknown
    return None


def _read_pulse_explore(channel: HidChannel, length: int) -> tuple[int | None, ChargeStatus] | None:
    reply = bytearray(length)
    for report_id in (0x82, 0xA0, 0xB0):
        reply[:] = b"\x00" * len(reply)
        reply[0] = report_id
        if not channel.get_feature(reply) or reply[0] != report_id:
            return None
    sides = reply[55]
    levels = [sides & 0x0F, sides >> 4]
    valid = [level for level in levels if level > 0]
    if not valid:
        return None
    percent = min(valid) * 100 // 15
    return min(100, percent), ChargeStatus.Unknown


def _read_hyperx_mouse(
    channel: HidChannel, protocol: str, receiver: bool
) -> tuple[int | None, ChargeStatus] | None:
    if protocol == "Haste2":
        if receiver:
            request = bytearray(64)
            request[0:2] = bytes([0x52, 1])
            if not channel.write_overlapped(bytes(request), 200):
                return None
            reply = bytearray(64)
            length = channel.read_overlapped(reply, 450)
            if length is not None and reply[0:3] == bytes([0x53, 1, 0]):
                return None, ChargeStatus.Sleeping
        request = bytearray(64)
        request[0:2] = bytes([0x50, 2])
        for _ in range(3):
            if not channel.write_overlapped(bytes(request), 200):
                return None
            reply = bytearray(64)
            length = channel.read_overlapped(reply, 350)
            parsed = _parse_hyperx(reply[: length or 0], protocol)
            if parsed is not None:
                return parsed
        return None
    request = bytearray(65)
    request[1] = 0x51
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(65)
    length = channel.read_overlapped(reply, 800)
    return _parse_hyperx(bytes(reply[: length or 0]), protocol)


def _parse_hyperx(reply: bytes, protocol: str) -> tuple[int | None, ChargeStatus] | None:
    if protocol == "HasteOriginal":
        if len(reply) < 7 or reply[0] != 0 or reply[1] != 0x51:
            return None
        percent, state = reply[5], reply[6]
    elif protocol == "Dart":
        if len(reply) < 7 or reply[0] != 0 or reply[1] != 0x51:
            return None
        if reply[2:6] == b"\x00\x02\xEC\x00":
            return None, ChargeStatus.Sleeping
        percent, state = reply[5], reply[6]
    elif protocol == "Haste2":
        if len(reply) < 4 or reply[0] != 0x51 or reply[1] != 2:
            return None
        percent, state = reply[2], reply[3]
    else:
        return None
    if percent > 100:
        return None
    if state == 0:
        status = ChargeStatus.Discharging
    elif state == 1:
        status = ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    elif state == 2 and protocol != "Dart":
        status = ChargeStatus.Full
    else:
        return None
    return percent, status


def _read_bitmouse(
    channel: HidChannel, zero: bool, receiver: bool
) -> tuple[int | None, ChargeStatus] | None:
    def query(command: int) -> int | None:
        target = int(not zero or receiver)
        request = bytearray(64)
        request[0:8] = bytes([8, 0, 0x72, 2, 0, target, command, 1])
        request[1] = 0x7D if zero else sum(request[2:8]) & 0xFF
        if not channel.write_overlapped(bytes(request), 200):
            return None
        reply = bytearray(64)
        length = channel.read_overlapped(reply, 700)
        if length is None or len(reply) < 8:
            return None
        if reply[0:8] != bytes([8, 0x72, 0, 0, 0, 0, 1, 0]) and (reply[0] != 8 or reply[1] != 0x72):
            return None
        if reply[2] != (0 if zero else 0xFF):
            return None
        if reply[5] != command:
            return None
        return reply[7]

    percent = query(7)
    if percent is None or percent > 100:
        return None
    if zero and receiver:
        charging = None
    elif zero:
        charging_value = query(8)
        charging = charging_value == 2 if charging_value is not None else None
    else:
        charging_value = query(0x0F)
        charging = charging_value == 1 if charging_value is not None else None
    if charging is True:
        status = ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    elif charging is False:
        status = ChargeStatus.Discharging
    else:
        status = ChargeStatus.Unknown
    return percent, status


def _read_fractal(channel: HidChannel, receiver: bool) -> tuple[int | None, ChargeStatus] | None:
    def query(recipient: int) -> tuple[int, int, int] | None:
        request = bytearray(64)
        request[0:3] = bytes([2, recipient, 0x21])
        if not channel.write_overlapped(bytes(request), 200):
            return None
        reply = bytearray(64)
        length = channel.read_overlapped(reply, 850)
        if length is None or len(reply) < 24 or reply[0:3] != bytes([2, recipient, 0x21]):
            return None
        return reply[4], reply[15], reply[23]

    if receiver:
        status = query(0x11)
        if status is not None and status[0] != 1:
            return None, ChargeStatus.Disconnected
    values = query(0xF1)
    if values is None:
        return None
    percent, powered_state = values[1], values[2]
    if percent > 100 or powered_state > 1:
        return None
    return percent, (
        ChargeStatus.Full if percent == 100 and powered_state else ChargeStatus.Charging
        if powered_state
        else ChargeStatus.Discharging
    )


def _read_cherry(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    request = bytearray(64)
    request[0:8] = bytes([4, 0x72, 0, 0x1A, 3, 0, 0, 0x55])
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(64)
    length = channel.read_overlapped(reply, 950)
    if length is None or len(reply) < 10 or reply[0] != 4 or reply[3] != 0x1A:
        return None
    percent, charge = reply[8], reply[9]
    if percent > 100 or charge > 1:
        return None
    return percent, (
        ChargeStatus.Discharging
        if charge == 0
        else ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    )


def _read_roccat(channel: HidChannel, headset: bool) -> tuple[int | None, ChargeStatus] | None:
    if headset:
        request = bytearray(65)
        request[0:5] = bytes([0, 0x8A, 7, 6, 1])
        if not channel.write_overlapped(bytes(request), 200):
            return None
        reply = bytearray(65)
        length = channel.read_overlapped(reply, 1100)
        if length is None or len(reply) < 13 or reply[0:5] != bytes([0, 0x8A, 0x83, 6, 2]):
            return None
        level, state = reply[5], reply[11]
        if state == 0 and level <= 5:
            return level * 20, ChargeStatus.Discharging
        if state == 1 and level <= 6:
            return None, ChargeStatus.Charging
        return None
    request = bytearray(65)
    request[0:3] = bytes([0, 0x90, 0x0A])
    if not channel.write_overlapped(bytes(request), 200):
        return None
    reply = bytearray(65)
    length = channel.read_overlapped(reply, 700)
    if length is None or len(reply) < 7 or reply[0:3] != bytes([0, 0x90, 0x0A]):
        return None
    if reply[3] == 3:
        return None, ChargeStatus.Sleeping
    if reply[3] == 4 and reply[6] <= 100:
        return reply[6], ChargeStatus.Unknown
    return None


def _read_raigor(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    reply = bytearray(8)
    if not channel.write_overlapped(bytes([0xB5, 5, 0, 0, 0, 0, 0, 0]), 1100):
        return None
    length = channel.read_overlapped(reply, 1100)
    if length is None or len(reply) < 8:
        return None
    if reply[0] != 0xB5 or reply[1] != 5 or reply[2] != 0x94 or reply[3] != 4:
        return None
    percent = reply[6]
    if not 1 <= percent <= 100:
        return None
    return percent, ChargeStatus.Unknown


def _read_atk_nano(channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    channel.flush_queue()
    if not channel.set_feature(bytes([0, 0x82, 0, 0, 0, 0, 0, 0, 0])):
        return None
    reply = bytearray(65)
    length = channel.read_overlapped(reply, 700)
    if length is None or len(reply) < 11 or reply[0:2] != bytes([0, 0x82]):
        return None
    if reply[10] == 0:
        return None, ChargeStatus.Sleeping
    value = reply[10]
    if (value & 0x7F) == 0:
        return None
    level = value & 0x7F
    if level > 100:
        return None
    return level, (
        ChargeStatus.Full if level == 100 and value & 0x80 else ChargeStatus.Charging
        if value & 0x80
        else ChargeStatus.Discharging
    )