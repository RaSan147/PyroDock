from __future__ import annotations

from ..hid import HidChannel, HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

CORSAIR_VID = 0x1B1C
BRAGI_USAGE_PAGE = 0xFF42
BRAGI_MAGIC = 0x08
BRAGI_GET = 0x02
PROP_BATTERY_LEVEL = 0x0F
PROP_BATTERY_STATUS = 0x10
PROP_SUBDEVICE_BITFIELD = 0x36

VOID_PIDS = {
    0x0A14, 0x0A16, 0x0A17, 0x0A1A, 0x0A1D, 0x0A2B, 0x0A38, 0x0A4F, 0x0A51, 0x0A52,
    0x0A55, 0x0A56, 0x0A75, 0x1B1C, 0x1B23, 0x1B27, 0x1B29, 0x1B2A,
}

BRAGI_MICE = {
    0x1BA6: ("Corsair Slipstream Wireless Mouse", True),
    0x1B81: ("Corsair Dark Core RGB Pro", True),
    0x1B80: ("Corsair Dark Core RGB Pro", False),
    0x1B7F: ("Corsair Dark Core RGB Pro SE", True),
    0x1B7E: ("Corsair Dark Core RGB Pro SE", False),
    0x1B66: ("Corsair Ironclaw RGB Wireless", True),
    0x1B4C: ("Corsair Ironclaw RGB Wireless", False),
    0x1B65: ("Corsair Harpoon RGB Wireless", True),
    0x1B5E: ("Corsair Harpoon RGB Wireless", False),
    0x1B96: ("Corsair Katar Pro Wireless", False),
    0x1B99: ("Corsair Sabre RGB Pro Wireless", False),
    0x1BB5: ("Corsair M65 RGB Ultra Wireless", False),
    0x1BD4: ("Corsair Darkstar Wireless", False),
    0x1BDB: ("Corsair Nightsabre Wireless", False),
    0x1BE3: ("Corsair Scimitar Elite Wireless", False),
    0x1BF0: ("Corsair M75 Air Wireless", False),
    0x1BF4: ("Corsair M75 Wireless", False),
}


def parse_void(packet: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(packet) < 5:
        return None
    status = packet[4]
    if status == 0:
        return None, ChargeStatus.Sleeping
    level = min(packet[2] & 0x7F, 100)
    if status in {4, 5}:
        status_value = ChargeStatus.Full if level >= 100 else ChargeStatus.Charging
    elif status in {1, 2}:
        status_value = ChargeStatus.Discharging
    else:
        return None
    return level, status_value


def parse_bragi_reply(reply: bytes) -> int | None:
    if len(reply) >= 7 and reply[0] == 0x00 and reply[2] == BRAGI_GET:
        body = reply[1:]
    elif len(reply) >= 6 and reply[1] == BRAGI_GET:
        body = reply
    else:
        return None
    if body[2] != 0:
        return None
    return body[3] | (body[4] << 8) | (body[5] << 16)


def decode_battery(raw_level: int, raw_status: int | None) -> tuple[int | None, ChargeStatus] | None:
    if raw_level > 1000:
        return None
    percent = min((raw_level + 5) // 10, 100)
    if raw_status == 1:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    elif raw_status == 3:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _get_property(handle: HidChannel, out_len: int, in_len: int, magic: int, prop: int) -> int | None:
    request = bytearray(out_len)
    if out_len >= 65:
        request[0] = 0x00
        request[1] = magic
        request[2] = BRAGI_GET
        request[3] = prop
    else:
        request[0] = magic
        request[1] = BRAGI_GET
        request[2] = prop
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(in_len)
    for _ in range(4):
        length = handle.read_overlapped(reply, 250)
        if length is None:
            break
        value = parse_bragi_reply(bytes(reply[:length]))
        if value is not None:
            return value
    return None


def _poll_void(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    request = bytearray(max(device.output_len, 2))
    request[0] = 0xC9
    request[1] = 0x64
    if not handle.write_overlapped(bytes(request), 300):
        return None
    reply = bytearray(max(device.input_len, 5))
    for _ in range(4):
        length = handle.read_overlapped(reply, 350)
        if length is not None and length >= 5 and reply[0] == 0x64:
            return parse_void(bytes(reply[:length]))
    return None


def _poll_bragi_mouse(device: HidDevice, dongle: bool, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    if device.output_len < 64 or device.input_len < 64:
        return None
    targets: list[int] = []
    if dongle:
        mask = _get_property(handle, device.output_len, device.input_len, BRAGI_MAGIC, PROP_SUBDEVICE_BITFIELD)
        if mask is not None:
            targets = [BRAGI_MAGIC | sub for sub in range(1, 7) if mask & (1 << sub)]
        if not targets:
            targets.append(BRAGI_MAGIC | 1)
    else:
        targets.append(BRAGI_MAGIC)

    for magic in targets:
        level = _get_property(handle, device.output_len, device.input_len, magic, PROP_BATTERY_LEVEL)
        if level is None:
            continue
        status = _get_property(handle, device.output_len, device.input_len, magic, PROP_BATTERY_STATUS)
        decoded = decode_battery(level, status)
        if decoded is not None:
            return decoded
    if dongle:
        return None, ChargeStatus.Sleeping
    return None


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    result: list[DeviceBattery] = []
    for device in hid:
        if device.vid != CORSAIR_VID:
            continue
        if device.container_id in claimed:
            continue
        if device.pid in VOID_PIDS:
            if device.usage_page != 0xFFC5 or device.usage != 0x0001:
                continue
            parsed = _poll_void(device, transport)
            if parsed is None:
                continue
            percent, status = parsed
            result.append(
                DeviceBattery.create(
                    device.stable_id(f"corsair:{device.pid:04x}"),
                    device.product or f"Corsair Wireless Headset ({device.pid:04X})",
                    DeviceKind.Headset,
                    ConnectionType.Wireless24G,
                    percent,
                    status,
                    container_id=device.container_id,
                )
            )
            continue
        mouse = BRAGI_MICE.get(device.pid)
        if mouse is None:
            continue
        name, dongle = mouse
        if device.usage_page != BRAGI_USAGE_PAGE or device.output_len < 64 or device.input_len < 64:
            continue
        parsed = _poll_bragi_mouse(device, dongle, transport)
        if parsed is None:
            if dongle:
                result.append(
                    DeviceBattery.create(
                        device.stable_id(f"corsair:{device.pid:04x}"),
                        name,
                        DeviceKind.Mouse,
                        ConnectionType.Wireless24G,
                        None,
                        ChargeStatus.Sleeping,
                        container_id=device.container_id,
                    )
                )
            continue
        percent, status = parsed
        if percent is None and not dongle:
            continue
        result.append(
            DeviceBattery.create(
                device.stable_id(f"corsair:{device.pid:04x}"),
                device.product if device.product and device.pid != 0x1BA6 else name,
                DeviceKind.Mouse,
                ConnectionType.Wireless24G if dongle else ConnectionType.Usb,
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result