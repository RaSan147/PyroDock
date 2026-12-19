from __future__ import annotations

import time
from itertools import pairwise

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind
from . import sonix

COMPX_VENDOR_IDS = (
    0x3554,
    0x373B,
    0x373E,
    0x37B0,
    0x3710,
    0x36A7,
    0x248A,
    0x352D,
    0x25A7,
    0x3555,
)

AURORA_VENDOR_IDS = (0x3554, 0x373E, 0x37B0)
GLORIOUS_VID = 0x258A
USAGE_PAGE_COMPX = 0xFF02
USAGE_PAGE_AURORA = 0xFFFF
COMPX_REPORT_ID = 0x08
COMPX_BATTERY_CMD = 0x04
COMPX_CHECKSUM_MAGIC = 0x55
COMPX_FRAME_LEN = 17
COMPX_REQUEST = bytes(
    [
        0x08,
        0x04,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x00,
        0x49,
    ]
)
AURORA_REPLY_TAG = 0xA1
AURORA_BATTERY_CMD = 0x83
AURORA_LEGACY_CMD = 0x8F
AURORA_REPORT_LEN = 65
COMPX_VOLTAGE_CURVE_MV = (
    3050,
    3420,
    3480,
    3540,
    3600,
    3660,
    3720,
    3760,
    3800,
    3840,
    3880,
    3920,
    3940,
    3960,
    3980,
    4000,
    4020,
    4040,
    4060,
    4080,
    4110,
)
MIN_VALID_VOLTAGE_MV = 2500
MAX_VALID_VOLTAGE_MV = 5000
AULA_CDEV_VID = 0x3554
AULA_F75_24G_PID = 0xFA09
AULA_F75_BT_PID = 0xFA08

GLORIOUS_MICE = (
    (0x2022, 0x2011, "Glorious Model O Wireless"),
    (0x2024, 0x2013, "Glorious Model O- Wireless"),
    (0x2023, 0x2012, "Glorious Model D Wireless"),
    (0x2025, 0x2014, "Glorious Model D- Wireless"),
)


def _compx_checksum(data: bytes) -> int:
    return (COMPX_CHECKSUM_MAGIC - sum(data)) & 0xFF


def _compx_voltage_to_percent(voltage: int | None) -> int | None:
    if voltage is None or not MIN_VALID_VOLTAGE_MV <= voltage <= MAX_VALID_VOLTAGE_MV:
        return None
    if voltage <= COMPX_VOLTAGE_CURVE_MV[0]:
        return 0
    if voltage >= COMPX_VOLTAGE_CURVE_MV[-1]:
        return 100
    for index, (low, high) in enumerate(pairwise(COMPX_VOLTAGE_CURVE_MV)):
        if voltage <= high:
            base = index * 5
            step = (voltage - low) * 5 // (high - low)
            return min(100, base + step)
    return 100


def _voltage_be(data: bytes, offset: int) -> int | None:
    if offset + 1 >= len(data):
        return None
    value = (data[offset] << 8) | data[offset + 1]
    if MIN_VALID_VOLTAGE_MV <= value <= MAX_VALID_VOLTAGE_MV:
        return value
    return None


def parse_compx_packet(data: bytes) -> tuple[int | None, ChargeStatus] | None:
    raw_level = state = voltage = None
    if len(data) >= COMPX_FRAME_LEN and data[0] == COMPX_REPORT_ID and data[1] == COMPX_BATTERY_CMD:
        if any(byte != 0 for byte in data[2:5]):
            return None
        if data[16] != _compx_checksum(data[:16]):
            return None
        raw_level, state = data[6], data[7]
        voltage = _voltage_be(data, 8)
    elif len(data) == 16 and data[0] == COMPX_REPORT_ID and data[1] == COMPX_BATTERY_CMD:
        if any(byte != 0 for byte in data[2:5]):
            return None
        raw_level, state = data[6], data[7]
        voltage = _voltage_be(data, 8)
    elif len(data) == 16 and data[0] == COMPX_BATTERY_CMD:
        if any(byte != 0 for byte in data[1:4]):
            return None
        expected = (
            COMPX_CHECKSUM_MAGIC
            - COMPX_REPORT_ID
            - sum(data[:15])
        ) & 0xFF
        if data[15] != expected:
            return None
        raw_level, state = data[5], data[6]
        voltage = _voltage_be(data, 7)
    else:
        return None

    if raw_level is None or state is None or raw_level > 100 or state > 3:
        return None
    if raw_level == 0 and state == 0 and voltage is None:
        return None, ChargeStatus.Sleeping

    percent = raw_level if 1 <= raw_level <= 100 else _compx_voltage_to_percent(voltage) or raw_level
    if state == 1 and percent > 80 and raw_level >= 80:
        percent = min(percent, raw_level)
    if raw_level < 100:
        percent = min(percent, 99)
    elif state == 2:
        percent = 100

    if state == 1:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    elif state == 2:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_aurora_packet(data: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(data) >= 9 and data[1] == AURORA_REPLY_TAG and data[4] == 0x02 and data[6] == AURORA_BATTERY_CMD:
        percent, state = data[8], data[7]
    elif len(data) >= 8 and data[0] == AURORA_REPLY_TAG and data[3] == 0x02 and data[5] == AURORA_BATTERY_CMD:
        percent, state = data[7], data[6]
    elif len(data) >= 7 and data[1] == AURORA_REPLY_TAG and data[2] == 0x02 and data[3] == AURORA_LEGACY_CMD:
        percent, state = data[6], data[5]
    elif len(data) >= 6 and data[0] == AURORA_REPLY_TAG and data[1] == 0x02 and data[2] == AURORA_LEGACY_CMD:
        percent, state = data[5], data[4]
    else:
        return None
    if percent > 100 or state > 3:
        return None
    if percent == 0 and state == 0:
        return None, ChargeStatus.Sleeping
    if state == 1:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    elif state == 2:
        status = ChargeStatus.Full
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_glorious_feature_reply(data: bytes, wired: bool) -> tuple[int | None, ChargeStatus] | None:
    if len(data) < 9:
        return None
    if data[1] == 0xA4:
        return None, ChargeStatus.Sleeping
    if data[1] != 0xA1 or data[6] != 0x83:
        return None
    percent = min(data[8], 100)
    if wired:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def parse_aula_f75_packet(data: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(data) < 20 or data[0] != 0x13 or (data[1] & 0x7F) != 0x4A:
        return None
    if sum(data[:19]) & 0xFF != data[19]:
        return None
    percent = data[5]
    if percent == 0:
        return None, ChargeStatus.Sleeping
    percent = min(percent, 100)
    charging = data[6] == 0x10
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def classify_compx_kind(name: str) -> DeviceKind:
    lowered = name.lower()
    if any(
        word in lowered
        for word in (
            "keyboard",
            "ak820",
            "f75",
            "f87",
            "f99",
            "aula",
            "ajazz ak",
            "k8 ",
        )
    ):
        return DeviceKind.Keyboard
    return DeviceKind.Mouse


def fallback_compx_name(vid: int, pid: int) -> str:
    if vid == 0x36A7:
        return f"WLMouse Wireless Mouse ({vid:04X}:{pid:04X})"
    if vid == 0x352D:
        return f"MCHOSE Wireless Mouse ({vid:04X}:{pid:04X})"
    if vid == 0x248A:
        return f"Wireless Gaming Device ({vid:04X}:{pid:04X})"
    return f"Wireless Gaming Mouse ({vid:04X}:{pid:04X})"


def matches_brand_name(product: str) -> bool:
    lowered = product.lower()
    return any(
        word in lowered
        for word in (
            "lamzu",
            "pulsar",
            "mchose",
            "wlmouse",
            "ajazz",
            "aula",
            "rawm",
            "attack shark",
            "attackshark",
            "vxe",
            "vgn",
            "atk ",
            "darmoshark",
            "zaopin",
            "scyrox",
            "ninjutso",
            "incott",
            "hitscan",
        )
    )


def infer_connection(product: str, status: ChargeStatus) -> ConnectionType:
    lowered = product.lower()
    if any(word in lowered for word in ("dongle", "receiver", "2.4g", "4k", "8k", "wireless")):
        return ConnectionType.Wireless24G
    if status in {ChargeStatus.Charging, ChargeStatus.Full} or "wired" in lowered:
        return ConnectionType.Usb
    return ConnectionType.Wireless24G


def is_non_mouse_product(product: str) -> bool:
    lowered = product.lower()
    return any(
        word in lowered
        for word in ("headset", "audio", "microphone", "gamepad", "controller")
    )


def is_aula_f75(device: HidDevice, product: str) -> bool:
    return (
        device.vid == AULA_CDEV_VID
        and device.usage_page == USAGE_PAGE_COMPX
        and device.output_len == 20
        and device.input_len == 20
        and (device.pid in {AULA_F75_24G_PID, AULA_F75_BT_PID} or "aula" in product.lower() or "f75" in product.lower())
    )


def _query_compx(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    sleeping = None
    handle = None
    if device.output_len >= COMPX_FRAME_LEN and device.input_len >= 16:
        handle = transport.open_rw_overlapped(device)
    if handle is not None:
        handle.flush_queue()
        request = bytearray(device.output_len)
        request[:COMPX_FRAME_LEN] = COMPX_REQUEST
        if handle.write_overlapped(bytes(request), 250):
            reply = bytearray(device.input_len)
            for _ in range(5):
                length = handle.read_overlapped(reply, 120)
                if length is None:
                    break
                parsed = parse_compx_packet(bytes(reply[:length]))
                if parsed is not None:
                    if parsed[0] is not None:
                        return parsed
                    sleeping = parsed
    if device.feature_len >= COMPX_FRAME_LEN:
        feature_handle = handle or transport.open_feature(device)
        feature = bytearray(max(device.feature_len, COMPX_FRAME_LEN))
        feature[0] = COMPX_REPORT_ID
        if feature_handle.get_feature(feature):
            parsed = parse_compx_packet(bytes(feature))
            if parsed is not None:
                return parsed
    return sleeping


def _query_aurora(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    handle.flush_queue()
    for new_protocol in (True, False):
        sent = False
        request = bytearray(max(device.feature_len, device.output_len, AURORA_REPORT_LEN))
        request[0] = 0x00
        if new_protocol:
            request[3] = 0x02
            request[4] = 0x02
            request[6] = AURORA_BATTERY_CMD
        else:
            request[2] = 0x02
            request[3] = AURORA_LEGACY_CMD
            request[4] = 0x01
        if device.feature_len >= AURORA_REPORT_LEN and handle.set_feature(bytes(request)) or device.output_len >= AURORA_REPORT_LEN and handle.write_overlapped(bytes(request), 250):
            sent = True
        if not sent:
            continue
        time.sleep(0.02)
        if device.feature_len >= AURORA_REPORT_LEN:
            feature = bytearray(device.feature_len)
            feature[0] = 0x00
            if handle.get_feature(feature):
                parsed = parse_aurora_packet(bytes(feature))
                if parsed is not None:
                    return parsed
        if device.input_len >= 64:
            reply = bytearray(max(device.input_len, AURORA_REPORT_LEN))
            for _ in range(4):
                length = handle.read_overlapped(reply, 120)
                if length is None:
                    break
                parsed = parse_aurora_packet(bytes(reply[:length]))
                if parsed is not None:
                    return parsed
    return None


def _query_glorious(device: HidDevice, transport, wired: bool) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_feature(device)
    length = max(device.feature_len, AURORA_REPORT_LEN)
    request = bytearray(length)
    request[3] = 0x02
    request[4] = 0x02
    request[6] = AURORA_BATTERY_CMD
    if not handle.set_feature(bytes(request)):
        return None
    time.sleep(0.045)
    reply = bytearray(length)
    if not handle.get_feature(reply):
        return None
    return parse_glorious_feature_reply(bytes(reply), wired)


def _query_aula_f75(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    request = bytearray(20)
    request[0] = 0x13
    request[1] = 0x4A
    request[19] = sum(request[:19]) & 0xFF
    if not handle.write_overlapped(bytes(request), 250):
        return None
    reply = bytearray(max(device.input_len, 20))
    for _ in range(4):
        length = handle.read_overlapped(reply, 200)
        if length is None:
            break
        parsed = parse_aula_f75_packet(bytes(reply[:length]))
        if parsed is not None:
            return parsed
    return None


def _reading(
    device: HidDevice,
    model_id: str,
    name: str,
    kind: DeviceKind,
    connection: ConnectionType,
    percent: int | None,
    status: ChargeStatus,
) -> DeviceBattery:
    return DeviceBattery.create(
        device.stable_id(model_id),
        name,
        kind,
        connection,
        percent,
        status,
        container_id=device.container_id,
    )


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {device.container_id for device in existing if device.container_id}
    seen: set[str] = set()
    pending: dict[str, DeviceBattery] = {}
    result: list[DeviceBattery] = []

    for device in hid:
        if sonix._matches(device):
            continue
        if device.container_id in claimed:
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        product = device.product

        if is_aula_f75(device, product):
            parsed = _query_aula_f75(device, transport) or (None, ChargeStatus.Sleeping)
            connection = (
                ConnectionType.Bluetooth
                if device.pid == AULA_F75_BT_PID
                else ConnectionType.Usb
                if parsed[1] in {ChargeStatus.Charging, ChargeStatus.Full}
                else ConnectionType.Wireless24G
            )
            item = _reading(
                device,
                f"aula:{device.vid:04x}:{device.pid:04x}",
                product or "AULA F75 Wireless",
                DeviceKind.Keyboard,
                connection,
                parsed[0],
                parsed[1],
            )
            seen.add(key)
            if item.percent is not None:
                result.append(item)
            else:
                pending[key] = item
            continue

        if is_non_mouse_product(product):
            continue

        glorious = next(
            (
                (wireless, wired, name)
                for wireless, wired, name in GLORIOUS_MICE
                if device.vid == GLORIOUS_VID and device.pid in {wireless, wired}
            ),
            None,
        )
        if glorious is not None:
            if "mi_02" not in device.path.lower() or device.feature_len < AURORA_REPORT_LEN:
                continue
            _wireless_pid, wired_pid, name = glorious
            is_wired = device.pid == wired_pid
            parsed = _query_glorious(device, transport, is_wired)
            if parsed is not None:
                seen.add(key)
                item = _reading(
                    device,
                    f"glorious:{device.pid:04x}",
                    product or name,
                    DeviceKind.Mouse,
                    ConnectionType.Usb if is_wired else ConnectionType.Wireless24G,
                    parsed[0],
                    parsed[1],
                )
                if item.percent is not None:
                    result.append(item)
                else:
                    pending[key] = item
            continue

        is_compx = device.vid in COMPX_VENDOR_IDS or (
            device.vid == GLORIOUS_VID and device.usage_page == USAGE_PAGE_COMPX
        ) or matches_brand_name(product)
        is_aurora = device.vid in AURORA_VENDOR_IDS or "lamzu" in product.lower()
        reading = None
        if (
            is_compx
            and device.usage_page == USAGE_PAGE_COMPX
            and (device.output_len >= COMPX_FRAME_LEN or device.feature_len >= COMPX_FRAME_LEN)
        ):
            reading = _query_compx(device, transport)
        elif (
            is_aurora
            and device.usage_page == USAGE_PAGE_AURORA
            and "mi_02" in device.path.lower()
            and (device.feature_len >= AURORA_REPORT_LEN or device.output_len >= AURORA_REPORT_LEN)
        ):
            reading = _query_aurora(device, transport)

        parsed = reading or (None, ChargeStatus.Sleeping)
        name = product or fallback_compx_name(device.vid, device.pid)
        item = _reading(
            device,
            f"compx:{device.vid:04x}:{device.pid:04x}",
            name,
            classify_compx_kind(name),
            infer_connection(name, parsed[1]),
            parsed[0],
            parsed[1],
        )
        seen.add(key)
        if item.percent is not None:
            result.append(item)
        else:
            pending[key] = item

    for key, item in pending.items():
        if key not in seen:
            result.append(item)
    return result