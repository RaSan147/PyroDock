from __future__ import annotations

from ..hid import HidChannel, HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

LOGITECH_VID = 0x046D
SW_ID_MASK = 0x0F
_next_sw_id = 1


def _next_id() -> int:
    global _next_sw_id
    _next_sw_id = _next_sw_id % 15 + 1
    return _next_sw_id


def _exchange(
    handle: HidChannel,
    report_id: int,
    report_len: int,
    dev_idx: int,
    feat_idx: int,
    func_sw: int,
    params: bytes,
) -> bytes | None:
    func_sw = (func_sw & ~SW_ID_MASK) | _next_id()
    request = bytearray(report_len)
    request[0] = report_id
    request[1] = dev_idx
    request[2] = feat_idx
    request[3] = func_sw
    for index, value in enumerate(params):
        if 4 + index < len(request):
            request[4 + index] = value
    handle.flush_queue()
    if not handle.write_overlapped(bytes(request), 150):
        return None
    reply = bytearray(max(report_len, 20))
    import time

    deadline = time.monotonic() + 0.15
    while time.monotonic() < deadline:
        length = handle.read_overlapped(reply, max(1, int((deadline - time.monotonic()) * 1000)))
        if length is None:
            continue
        if length < 7 or reply[0] not in (report_id, 0x10 if report_id == 0x11 else report_id):
            continue
        if reply[1] != dev_idx and not (dev_idx == 0xFF and reply[1] == 0x00):
            continue
        if reply[2] in {0x8F, 0xFF}:
            if reply[3] == feat_idx and reply[4] == func_sw:
                return None
            continue
        if reply[2] == feat_idx and reply[3] == func_sw:
            return bytes(reply[: length if reply[0] != 0x10 else 7])
    return None


def _find_feature(
    handle: HidChannel,
    report_id: int,
    report_len: int,
    dev_idx: int,
    feature_id: int,
) -> int | None:
    reply = _exchange(
        handle,
        report_id,
        report_len,
        dev_idx,
        0x00,
        0x0A,
        bytes([(feature_id >> 8) & 0xFF, feature_id & 0xFF]),
    )
    if reply is None or len(reply) < 5 or reply[4] == 0:
        return None
    return reply[4]


def _voltage_to_percent(mv: int) -> int:
    table = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3500, 0),
    ]
    if mv >= table[0][0]:
        return 100
    for index in range(len(table) - 1):
        high, high_pct = table[index]
        low, low_pct = table[index + 1]
        if mv >= low:
            return low_pct + (mv - low) * (high_pct - low_pct) // (high - low)
    return 0


def _decode_battery(percent: int, state: int) -> tuple[int, ChargeStatus] | None:
    if percent > 100:
        return None
    status = {
        0: ChargeStatus.Discharging,
        1: ChargeStatus.Charging,
        2: ChargeStatus.Charging,
        3: ChargeStatus.Full,
        4: ChargeStatus.Charging,
    }.get(state)
    if status is None:
        return None
    if state == 0 and percent == 0:
        return None
    return percent, status


def _read_battery(
    handle: HidChannel,
    report_id: int,
    report_len: int,
    dev_idx: int,
) -> tuple[int, ChargeStatus] | None:
    for feature_id, function in ((0x1004, 0x1A), (0x1000, 0x0A)):
        feature = _find_feature(handle, report_id, report_len, dev_idx, feature_id)
        if feature is None:
            continue
        reply = _exchange(handle, report_id, report_len, dev_idx, feature, function, b"")
        if reply is not None and len(reply) >= 7:
            decoded = _decode_battery(reply[4], reply[6])
            if decoded is not None:
                return decoded

    feature = _find_feature(handle, report_id, report_len, dev_idx, 0x1001)
    if feature is None:
        return None
    reply = _exchange(handle, report_id, report_len, dev_idx, feature, 0x0A, b"")
    if reply is None or len(reply) < 7:
        return None
    millivolts = (reply[4] << 8) | reply[5]
    if not 3000 <= millivolts <= 4500:
        return None
    percent = _voltage_to_percent(millivolts)
    flags = reply[6]
    if flags & 0x80:
        if (flags & 0x07) == 2 or percent >= 100:
            return percent, ChargeStatus.Full
        return percent, ChargeStatus.Charging
    return percent, ChargeStatus.Discharging


def _collections(hid: list[HidDevice]) -> list[tuple[HidDevice, int, int]]:
    result = []
    for device in hid:
        if device.vid != LOGITECH_VID:
            continue
        allowed = device.usage_page in (0xFF00, 0xFF43) or (
            device.pid == 0x0AC4 and device.usage_page == 0x000C
        )
        if not allowed:
            continue
        if (device.output_len, device.input_len) == (20, 20):
            result.append((device, 0x11, 20))
        elif (device.output_len, device.input_len) == (7, 7):
            result.append((device, 0x10, 7))
    result.sort(key=lambda item: -item[2])
    return result


_KIND_KEYWORDS = {
    DeviceKind.Headset: ("headset", "g733", "g435", "g533", "g535", "g933", "g935", "astro", "zone"),
    DeviceKind.Keyboard: ("keyboard", "mx keys", "g915", "k380"),
}


def _kind(name: str) -> DeviceKind:
    lowered = name.lower()
    for kind, keywords in _KIND_KEYWORDS.items():
        if any(word in lowered for word in keywords):
            return kind
    return DeviceKind.Mouse


def _is_bluetooth(device: HidDevice) -> bool:
    path = device.path.lower()
    return path.endswith("bt") or 0xB012 <= device.pid <= 0xB0FF or 0xB317 <= device.pid <= 0xB3FF


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    result: list[DeviceBattery] = []
    seen: set[str] = set()
    for device, report_id, report_len in _collections(hid):
        if device.container_id in claimed:
            continue
        key = f"{device.pid}:{device.container_id or device.path}"
        if key in seen:
            continue
        handle = transport.open_rw_overlapped(device)
        bluetooth = _is_bluetooth(device)
        connection = ConnectionType.Bluetooth if bluetooth else ConnectionType.Wireless24G
        base_name = device.product or f"Logitech ({device.pid:04X})"
        found = False
        indices = [0xFF] if bluetooth else [0xFF, *range(1, 7)]
        for index in indices:
            reading = _read_battery(handle, report_id, report_len, index)
            if reading is None:
                continue
            percent, status = reading
            result.append(
                DeviceBattery.create(
                    device.stable_id(f"logitech:{device.pid:04x}:{index}"),
                    base_name,
                    _kind(base_name),
                    connection,
                    percent,
                    status,
                    container_id=device.container_id,
                )
            )
            seen.add(key)
            found = True
            if bluetooth:
                break
        if not found:
            seen.add(key)
    return result