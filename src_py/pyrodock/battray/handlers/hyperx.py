from __future__ import annotations

import time
from itertools import pairwise

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

HP_VID = 0x03F0
KINGSTON_VID = 0x0951

CLOUD2 = "cloud2"
CLOUD_ALPHA = "cloud_alpha"
CLOUD3 = "cloud3"
CLOUD3S = "cloud3s"
CLOUD_ALPHA2 = "cloud_alpha2"
CLOUD_FLIGHT = "cloud_flight"


class _Spec:
    def __init__(self, vid: int, pid: int, name: str, proto: str):
        self.vid = vid
        self.pid = pid
        self.name = name
        self.proto = proto


SPECS = (
    _Spec(HP_VID, 0x0696, "HyperX Cloud II Wireless", CLOUD2),
    _Spec(HP_VID, 0x018B, "HyperX Cloud II Wireless", CLOUD2),
    _Spec(KINGSTON_VID, 0x1718, "HyperX Cloud II Wireless", CLOUD2),
    _Spec(HP_VID, 0x098D, "HyperX Cloud Alpha Wireless", CLOUD_ALPHA),
    _Spec(HP_VID, 0x05B7, "HyperX Cloud III Wireless", CLOUD3),
    _Spec(HP_VID, 0x02CC, "HyperX Cloud III S Wireless", CLOUD3S),
    _Spec(HP_VID, 0x06BE, "HyperX Cloud III S Wireless", CLOUD3S),
    _Spec(HP_VID, 0x08BE, "HyperX Cloud Alpha 2 Wireless", CLOUD_ALPHA2),
    _Spec(KINGSTON_VID, 0x16C4, "HyperX Cloud Flight Wireless", CLOUD_FLIGHT),
    _Spec(KINGSTON_VID, 0x1723, "HyperX Cloud Flight Wireless", CLOUD_FLIGHT),
)


def parse_cloud2_level(resp: bytes) -> int | None:
    if len(resp) >= 8 and resp[0] in {0x06, 0x0B} and resp[1:4] == b"\xff\xbb\x02":
        return min(resp[7], 100)
    return None


def parse_cloud2_charging(resp: bytes) -> bool | None:
    if len(resp) >= 5 and resp[0] in {0x06, 0x0B} and resp[1:4] == b"\xff\xbb\x03":
        return resp[4] == 1
    return None


def _cloud2_exchange(handle, out_len: int, in_len: int, command: int) -> bytes | None:
    request = bytearray(max(out_len, 52))
    request[0:4] = bytes([0x06, 0xFF, 0xBB, command])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    time.sleep(0.08)
    reply = bytearray(max(in_len, 20))
    length = handle.read_overlapped(reply, 400)
    if length is None:
        return None
    return bytes(reply[:length])


def poll_cloud2(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    level = _cloud2_exchange(handle, device.output_len, device.input_len, 0x02)
    percent = parse_cloud2_level(level) if level is not None else None
    if percent is None:
        return None
    if percent == 0:
        return None, ChargeStatus.Sleeping
    charging = False
    charging_reply = _cloud2_exchange(handle, device.output_len, device.input_len, 0x03)
    if charging_reply is not None:
        charging = parse_cloud2_charging(charging_reply) or False
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _cloud_alpha_exchange(handle, out_len: int, in_len: int, subcommand: int) -> bytes | None:
    request = bytearray(max(out_len, 31))
    request[0:3] = bytes([0x21, 0xBB, subcommand])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(max(in_len, 31))
    length = handle.read_overlapped(reply, 450)
    if length is None:
        return None
    return bytes(reply[:length])


def poll_cloud_alpha(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    connection = _cloud_alpha_exchange(handle, device.output_len, device.input_len, 0x03)
    if connection is None or len(connection) < 4 or connection[3] == 0x01:
        return None, ChargeStatus.Sleeping
    charging_reply = _cloud_alpha_exchange(handle, device.output_len, device.input_len, 0x0C)
    charging = charging_reply is not None and len(charging_reply) >= 4 and charging_reply[3] == 0x01
    battery = _cloud_alpha_exchange(handle, device.output_len, device.input_len, 0x0B)
    if battery is None or len(battery) < 4:
        return None
    percent = min(battery[3], 100)
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_cloud3_reply(resp: bytes, expected_sub: int) -> bytes | None:
    if len(resp) >= 6 and resp[0:2] == b"\x00\x66":
        body = resp[1:]
    elif len(resp) >= 5 and resp[0] == 0x66:
        body = resp
    else:
        return None
    return body if len(body) >= 5 and body[1] == expected_sub else None


def _cloud3_query(handle, out_len: int, in_len: int, sub: int) -> bytes | None:
    request = bytearray(max(out_len, 52))
    request[0:2] = bytes([0x66, sub])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(max(in_len, 20))
    for _ in range(4):
        length = handle.read_overlapped(reply, 300)
        if length is None:
            break
        body = parse_cloud3_reply(bytes(reply[:length]), sub)
        if body is not None:
            return body
    return None


def poll_cloud3(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    battery = _cloud3_query(handle, device.output_len, device.input_len, 0x89)
    if battery is None or len(battery) < 5:
        return None
    percent = battery[4]
    if percent == 0 or percent > 100:
        return None, ChargeStatus.Sleeping
    charging_reply = _cloud3_query(handle, device.output_len, device.input_len, 0x8A)
    charging = charging_reply is not None and len(charging_reply) > 4 and charging_reply[4] == 0x01
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_cloud3s_reply(resp: bytes, expected_op: int) -> int | None:
    if (
        len(resp) >= 7
        and resp[0:5] == bytes([0x0C, 0x02, 0x03, 0x01, 0x00])
        and resp[5] == expected_op
    ):
        return resp[6]
    return None


def cloud3s_control_collection(device: HidDevice) -> bool:
    return (
        device.usage_page == 0x01C0
        and device.usage == 0x0001
        and device.output_len >= 64
        and device.input_len >= 7
    )


CLOUD3S_LINK_STATE = 0x02
CLOUD3S_BATTERY = 0x06
CLOUD3S_CHARGE_STATE = 0x48


def cloud3s_value(resp: bytes, opcode: int) -> int | None:
    if opcode == CLOUD3S_LINK_STATE:
        return parse_cloud3s_reply(resp, opcode)
    event = {CLOUD3S_BATTERY: 0x01, CLOUD3S_CHARGE_STATE: 0x0A}.get(opcode)
    if event is not None and len(resp) >= 6 and resp[:5] == bytes([0x0D, 0x02, 0x03, 0x00]) and resp[4] == event:
        return resp[5]
    return parse_cloud3s_reply(resp, opcode)


def _cloud3s_query(handle, device: HidDevice, opcode: int, timeout_ms: int = 1500) -> int | None:
    request = bytearray(device.output_len)
    request[:6] = bytes([0x0C, 0x02, 0x03, 0x01, 0x00, opcode])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    deadline = time.monotonic() + timeout_ms / 1000
    reply = bytearray(device.input_len)
    while time.monotonic() < deadline:
        remaining = max(1, int((deadline - time.monotonic()) * 1000))
        length = handle.read_overlapped(reply, remaining)
        if length is None:
            continue
        value = cloud3s_value(bytes(reply[:length]), opcode)
        if value is not None:
            return value
    return None


def read_cloud3s_battery(handle, device: HidDevice) -> tuple[int | None, ChargeStatus] | None:
    initial = _cloud3s_query(handle, device, CLOUD3S_BATTERY)
    if initial is not None and 0 <= initial <= 100:
        percent = initial
    else:
        link = _cloud3s_query(handle, device, CLOUD3S_LINK_STATE)
        if link in {0, 1}:
            return None, ChargeStatus.Sleeping
        retry = _cloud3s_query(handle, device, CLOUD3S_BATTERY)
        if retry is not None and 0 <= retry <= 100:
            percent = retry
        elif link == 2:
            return None, ChargeStatus.Unknown
        else:
            return None, ChargeStatus.Sleeping

    charge = _cloud3s_query(handle, device, CLOUD3S_CHARGE_STATE)
    if charge == 0:
        status = ChargeStatus.Discharging
    elif charge == 2 or (charge == 1 and percent == 100):
        status = ChargeStatus.Full
    elif charge == 1:
        status = ChargeStatus.Charging
    else:
        status = ChargeStatus.Unknown
    return percent, status


def parse_alpha2_reply(resp: bytes, expected_cmd: int, expected_sub: int) -> bytes | None:
    if len(resp) >= 5 and resp[0:2] == bytes([0x00, expected_cmd]):
        body = resp[1:]
    elif len(resp) >= 4 and resp[0] == expected_cmd:
        body = resp
    else:
        return None
    return body if len(body) >= 4 and body[1] == expected_sub else None


def _alpha2_query(handle, out_len: int, in_len: int, cmd: int, sub: int) -> bytes | None:
    request = bytearray(out_len)
    if out_len >= 64:
        request[0:3] = bytes([0x00, cmd, sub])
    else:
        request[0:2] = bytes([cmd, sub])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(in_len)
    for _ in range(4):
        length = handle.read_overlapped(reply, 300)
        if length is None:
            break
        body = parse_alpha2_reply(bytes(reply[:length]), cmd + 1, sub)
        if body is not None:
            return body
    return None


def poll_cloud_alpha2(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    if device.output_len < 64 or device.input_len < 12:
        return None
    connection = _alpha2_query(handle, device.output_len, device.input_len, 0x52, 0x01)
    if connection is None or len(connection) < 3 or connection[2] == 0x00:
        return None, ChargeStatus.Sleeping
    battery = _alpha2_query(handle, device.output_len, device.input_len, 0x50, 0x02)
    if battery is None or len(battery) < 4:
        return None
    percent = battery[2]
    if percent > 100:
        return None
    charging = battery[3] == 0x01
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_cloud_flight_packet(resp: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(resp) >= 6 and resp[0:2] == b"\x00\x21":
        mv = (resp[4] << 8) | resp[5]
    elif (len(resp) >= 15 and resp[0] == 0x21) or (len(resp) >= 5 and resp[0] != 0x00):
        mv = (resp[3] << 8) | resp[4]
    else:
        return None
    if mv == 0:
        return None, ChargeStatus.Sleeping
    if mv > 0x100B:
        return 99, ChargeStatus.Charging
    curve = (
        (3300, 0),
        (3500, 10),
        (3650, 25),
        (3740, 45),
        (3830, 65),
        (3930, 82),
        (4030, 95),
        (4100, 100),
    )
    if mv <= curve[0][0]:
        percent = 0
    elif mv >= curve[-1][0]:
        percent = 100
    else:
        percent = 50
        for (low, low_pct), (high, high_pct) in pairwise(curve):
            if mv <= high:
                percent = low_pct + ((mv - low) * (high_pct - low_pct)) // (high - low)
                break
    return percent, ChargeStatus.Discharging


def poll_cloud_flight(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    if device.output_len < 20 or device.input_len < 15:
        return None
    request = bytearray(device.output_len)
    request[0:3] = bytes([0x21, 0xFF, 0x05])
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(device.input_len)
    length = handle.read_overlapped(reply, 450)
    if length is None:
        return None
    return parse_cloud_flight_packet(bytes(reply[:length]))


def _reading(
    device: HidDevice,
    model_id: str,
    name: str,
    percent: int | None,
    status: ChargeStatus,
) -> DeviceBattery:
    return DeviceBattery.create(
        device.stable_id(model_id),
        name,
        DeviceKind.Headset,
        ConnectionType.Wireless24G,
        percent,
        status,
        container_id=device.container_id,
    )


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {device.container_id for device in existing if device.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    for device in hid:
        if device.vid not in {HP_VID, KINGSTON_VID}:
            continue
        spec = next((item for item in SPECS if item.vid == device.vid and item.pid == device.pid), None)
        if spec is None:
            continue
        if device.container_id in claimed:
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        if spec.proto == CLOUD2 and (device.usage_page != 0xFF90 or device.usage != 0x0303):
            continue
        if spec.proto == CLOUD_ALPHA and (device.usage_page < 0xFF00 or device.output_len < 31 or device.input_len < 31):
            continue
        if spec.proto == CLOUD3 and (device.usage_page < 0xFF00 or device.output_len < 52 or device.input_len < 10):
            continue
        if spec.proto == CLOUD3S and not cloud3s_control_collection(device):
            continue
        if spec.proto == CLOUD_ALPHA2 and (device.usage_page != 0xFF13 or device.usage != 0xFF00 or device.output_len < 64):
            continue
        if spec.proto == CLOUD_FLIGHT and (device.usage_page < 0xFF00 or device.output_len < 20 or device.input_len < 15):
            continue

        handle = transport.open_rw_overlapped(device)
        handle.flush_queue()
        if spec.proto == CLOUD2:
            parsed = poll_cloud2(device, transport)
        elif spec.proto == CLOUD_ALPHA:
            parsed = poll_cloud_alpha(device, transport)
        elif spec.proto == CLOUD3:
            parsed = poll_cloud3(device, transport)
        elif spec.proto == CLOUD3S:
            parsed = read_cloud3s_battery(handle, device)
        elif spec.proto == CLOUD_ALPHA2:
            parsed = poll_cloud_alpha2(device, transport)
        else:
            parsed = poll_cloud_flight(device, transport)
        if parsed is None:
            continue
        seen.add(key)
        result.append(
            _reading(
                device,
                f"hyperx:{device.vid:04x}:{device.pid:04x}",
                device.product or spec.name,
                parsed[0],
                parsed[1],
            )
        )
    return result