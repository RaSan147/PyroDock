from __future__ import annotations

from dataclasses import dataclass

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

ASUS_VID = 0x0B05

DIRECT = "direct"
DISCRETE = "discrete"
CARRY = "carry"


@dataclass(frozen=True)
class _MouseSpec:
    pid: int
    name: str
    endpoint: str
    report_id: int
    connection: ConnectionType
    fmt: str


@dataclass(frozen=True)
class _KeyboardSpec:
    pid: int
    name: str
    endpoint: str
    report_id: int
    offset: int
    connection: ConnectionType


WIRED_ONLY_PIDS = {
    0x197B,
    0x195C,
    0x1C8F,
    0x1A24,
    0x1898,
    0x1877,
    0x18DD,
    0x1910,
    0x1AB5,
    0x19F6,
    0x1A03,
    0x189E,
    0x1958,
    0x1847,
    0x18E1,
    0x190E,
    0x1A88,
    0x1A8F,
}

MICE = (
    _MouseSpec(0x1ACE, "ASUS ROG Omni Mouse", "mi_02&col03", 0x03, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1AD0, "ROG Harpe II Ace", "mi_02&col03", 0x03, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A94, "ROG Harpe Ace Aim Lab", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A92, "ROG Harpe Ace Aim Lab", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1B67, "ROG Harpe Ace Extreme", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1B63, "ROG Harpe Ace Mini", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1C69, "ROG Harpe II Ace", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1B16, "ROG Keris II Ace", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1C0C, "ROG Keris II Origin", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1D4C, "ROG Keris II Origin", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1A68, "ROG Keris Wireless AimPoint", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A66, "ROG Keris Wireless AimPoint", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1960, "ROG Keris Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x195E, "ROG Keris Wireless", "mi_00", 0x00, ConnectionType.Usb, DISCRETE),
    _MouseSpec(0x1A59, "ROG Keris Wireless EVA", "mi_00", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x1A57, "ROG Keris Wireless EVA", "mi_00", 0x00, ConnectionType.Usb, DISCRETE),
    _MouseSpec(0x1A72, "ROG Gladius III AimPoint", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A70, "ROG Gladius III AimPoint", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1B0C, "ROG Gladius III AimPoint EVA-02", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1B0A, "ROG Gladius III AimPoint EVA-02", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x197F, "ROG Gladius III Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x197D, "ROG Gladius III Wireless", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x18A0, "ROG Gladius II Wireless", "mi_02", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x1A1A, "ROG Chakram X", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A18, "ROG Chakram X", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x18E5, "ROG Chakram", "mi_00", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x18E3, "ROG Chakram", "mi_00", 0x00, ConnectionType.Usb, DISCRETE),
    _MouseSpec(0x1979, "ROG Spatha X", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1977, "ROG Spatha X", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1908, "ROG Pugio II", "mi_00", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x1906, "ROG Pugio II", "mi_00", 0x00, ConnectionType.Usb, DISCRETE),
    _MouseSpec(0x1949, "ROG Strix Impact II Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DISCRETE),
    _MouseSpec(0x1947, "ROG Strix Impact II Wireless", "mi_00", 0x00, ConnectionType.Usb, DISCRETE),
    _MouseSpec(0x18B4, "ROG Strix Carry", "mi_01", 0x00, ConnectionType.Wireless24G, CARRY),
    _MouseSpec(0x19F4, "TUF Gaming M4 Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1A8D, "TUF Gaming M4 Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1AF5, "TUF Gaming Mini Wireless", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1AF3, "TUF Gaming Mini Wireless", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1C57, "TUF Gaming Mini Miku", "mi_00", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1C56, "TUF Gaming Mini Miku", "mi_00", 0x00, ConnectionType.Usb, DIRECT),
    _MouseSpec(0x1CD3, "ASUS ProArt MD301", "mi_03", 0x00, ConnectionType.Wireless24G, DIRECT),
    _MouseSpec(0x1CD5, "ASUS ProArt MD301", "mi_03", 0x00, ConnectionType.Usb, DIRECT),
)

KEYBOARDS = (
    _KeyboardSpec(0x1ACE, "ASUS ROG Omni Keyboard", "mi_02&col02", 0x02, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1A85, "ROG Azoth", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1A83, "ROG Azoth", "mi_01", 0x00, 6, ConnectionType.Usb),
    _KeyboardSpec(0x1B3F, "ROG Azoth Extreme", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1CEF, "ROG Azoth Extreme SE", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1C25, "ROG Azoth X", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1C24, "ROG Azoth X", "mi_01", 0x00, 6, ConnectionType.Usb),
    _KeyboardSpec(0x1AAE, "ROG Strix Scope II 96 Wireless", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1B78, "ROG Strix Scope II 96 RX Wireless", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1A07, "ROG Strix Scope RX TKL Wireless", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
    _KeyboardSpec(0x1A05, "ROG Strix Scope RX TKL Wireless", "mi_01", 0x00, 6, ConnectionType.Usb),
    _KeyboardSpec(0x193E, "ROG Falchion", "mi_01", 0x00, 11, ConnectionType.Wireless24G),
    _KeyboardSpec(0x193C, "ROG Falchion", "mi_01", 0x00, 11, ConnectionType.Usb),
    _KeyboardSpec(0x1B04, "ROG Falchion RX", "mi_01", 0x00, 11, ConnectionType.Wireless24G),
    _KeyboardSpec(0x196B, "ROG Claymore II", "mi_01", 0x00, 6, ConnectionType.Wireless24G),
)

_SKIP_PRODUCT_WORDS = (
    "keyboard",
    "azoth",
    "falchion",
    "scope",
    "flare",
    "claymore",
    "aura",
    "headset",
    "delta",
    "cetra",
)


def _parse_mouse(resp: bytes, fmt: str) -> tuple[int | None, ChargeStatus] | None:
    if len(resp) < 11 or resp[1] != 0x12 or resp[2] != 0x07:
        return None
    raw = {DIRECT: resp[5], DISCRETE: resp[5] * 25, CARRY: resp[7] * 25}[fmt]
    charging = resp[10] > 0
    if raw == 0 and not charging:
        return None, ChargeStatus.Sleeping
    percent = min(raw, 100)
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _parse_keyboard(resp: bytes, offset: int) -> tuple[int | None, ChargeStatus] | None:
    if len(resp) <= max(offset, 9) or resp[1] != 0x12 or resp[2] != 0x01:
        return None
    raw = resp[offset]
    charging = resp[9] == 1
    if raw == 0 and not charging:
        return None, ChargeStatus.Sleeping
    percent = min(raw, 100)
    if charging:
        status = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status = ChargeStatus.Discharging
    return percent, status


def _query_mouse(
    device: HidDevice,
    transport,
    report_id: int,
    fmt: str,
) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    if device.output_len < 11 or device.input_len < 11:
        return None
    request = bytearray(device.output_len)
    request[0] = report_id
    request[1] = 0x12
    request[2] = 0x07
    reply = bytearray(device.input_len)
    for _ in range(2):
        if not handle.write_overlapped(bytes(request), 300):
            return None
        for _ in range(6):
            length = handle.read_overlapped(reply, 300)
            if length is None:
                break
            parsed = _parse_mouse(bytes(reply[:length]), fmt)
            if parsed is not None:
                return parsed
    return None


def _query_keyboard(
    device: HidDevice,
    transport,
    report_id: int,
    offset: int,
) -> tuple[int | None, ChargeStatus] | None:
    handle = transport.open_rw_overlapped(device)
    if device.output_len < 12 or device.input_len < 12:
        return None
    request = bytearray(device.output_len)
    request[0] = report_id
    request[1] = 0x12
    request[2] = 0x01
    reply = bytearray(device.input_len)
    for _ in range(2):
        if not handle.write_overlapped(bytes(request), 300):
            return None
        for _ in range(5):
            length = handle.read_overlapped(reply, 300)
            if length is None:
                break
            parsed = _parse_keyboard(bytes(reply[:length]), offset)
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


def _name(device: HidDevice, fallback: str | None) -> str:
    if device.product and device.pid != 0x1ACE:
        return device.product
    return fallback or f"ASUS Wireless Mouse ({device.pid:04X})"


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    sleeping: dict[str, DeviceBattery] = {}

    for device in hid:
        if device.vid != ASUS_VID or device.pid in WIRED_ONLY_PIDS:
            continue
        if any(spec.pid == device.pid and spec.pid != 0x1ACE for spec in KEYBOARDS):
            continue
        if device.container_id in claimed:
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        if device.output_len < 64 or device.input_len < 64:
            continue

        path = device.path.lower()
        spec = next((item for item in MICE if item.pid == device.pid), None)
        if spec is not None:
            if spec.endpoint not in path:
                continue
            report_id, fmt, connection = spec.report_id, spec.fmt, spec.connection
            fallback = spec.name
        else:
            if device.usage_page < 0xFF00 or "mi_00" not in path:
                continue
            product = device.product.lower()
            if any(word in product for word in _SKIP_PRODUCT_WORDS):
                continue
            report_id, fmt, connection = 0x00, DIRECT, ConnectionType.Wireless24G
            fallback = None

        parsed = _query_mouse(device, transport, report_id, fmt)
        if parsed is None:
            if spec is not None and spec.connection == ConnectionType.Wireless24G:
                name = _name(device, spec.name)
                sleeping[key] = _reading(
                        device,
                        f"asus:{device.pid:04x}",
                        name,
                        DeviceKind.Mouse,
                        spec.connection,
                        None,
                        ChargeStatus.Sleeping,
                    )
            continue
        if spec is None and parsed[0] is None:
            continue
        seen.add(key)
        sleeping.pop(key, None)
        name = _name(device, fallback)
        result.append(
            _reading(
                device,
                f"asus:mouse:{device.pid:04x}",
                name,
                DeviceKind.Mouse,
                connection,
                parsed[0],
                parsed[1],
            )
        )

    for item in sleeping.values():
        if any(existing_item.id == item.id for existing_item in result):
            continue
        if any(
            device.connection == ConnectionType.Usb and device.status != ChargeStatus.Sleeping
            for device in result
        ) and item.name == "ASUS ROG Omni Mouse":
            continue
        result.append(item)

    keyboard_devices = [
        device
        for device in hid
        if device.vid == ASUS_VID
        and device.pid in {spec.pid for spec in KEYBOARDS}
        and device.output_len >= 64
        and device.input_len >= 64
        and not any(
            existing_item.id == device.stable_id(f"asus:kb:{device.pid:04x}")
            for existing_item in existing
        )
        and not any(
            existing_item.id == device.stable_id(f"asus:kb:{device.pid:04x}")
            for existing_item in result
        )
    ]
    for device in keyboard_devices:
        spec = next(
            (
                item
                for item in KEYBOARDS
                if item.pid == device.pid and item.endpoint in device.path.lower()
            ),
            None,
        )
        if spec is None:
            continue
        parsed = _query_keyboard(device, transport, spec.report_id, spec.offset)
        if parsed is None:
            continue
        if parsed[0] is None and device.pid == 0x1ACE:
            continue
        name = device.product if device.product and device.pid != 0x1ACE else spec.name
        result.append(
            _reading(
                device,
                f"asus:kb:{device.pid:04x}",
                name,
                DeviceKind.Keyboard,
                spec.connection,
                parsed[0],
                parsed[1],
            )
        )

    return result