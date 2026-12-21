from __future__ import annotations

import time

from ..hid import HidDevice
from ..model import ChargeStatus, ConnectionType, DeviceBattery, DeviceKind

RAZER_VID = 0x1532
VIPER_V3_PRO_USB = 0x00C0
VIPER_V3_PRO_RECEIVER = 0x00C1

HEADSET_PIDS = {
    0x051A: "Razer Nari",
    0x051C: "Razer Nari Ultimate",
    0x051E: "Razer Nari Essential",
    0x0528: "Razer BlackShark V2 Pro",
    0x0534: "Razer Kraken V3 Pro",
    0x053A: "Razer Kaira Pro",
    0x0541: "Razer Barracuda Pro",
    0x0546: "Razer Barracuda X",
    0x0555: "Razer BlackShark V2 Pro (2023)",
    0x0558: "Razer Kraken V4 Pro",
}

KNOWN_PIDS = {
    0x00CC: ("Razer DeathAdder V4 Pro", 0x1F, ConnectionType.Usb),
    0x00CD: ("Razer DeathAdder V4 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00C4: ("Razer Basilisk V3 Pro 35K", 0x1F, ConnectionType.Usb),
    0x00C5: ("Razer Basilisk V3 Pro 35K", 0x1F, ConnectionType.Wireless24G),
    VIPER_V3_PRO_USB: ("Razer Viper V3 Pro", 0x1F, ConnectionType.Usb),
    VIPER_V3_PRO_RECEIVER: ("Razer Viper V3 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00B8: ("Razer Viper V3 HyperSpeed", 0x1F, ConnectionType.Wireless24G),
    0x00A5: ("Razer Viper V2 Pro", 0x1F, ConnectionType.Usb),
    0x00A6: ("Razer Viper V2 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00B6: ("Razer DeathAdder V3 Pro", 0x1F, ConnectionType.Usb),
    0x00B7: ("Razer DeathAdder V3 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00C2: ("Razer DeathAdder V3 HyperSpeed", 0x1F, ConnectionType.Usb),
    0x00C3: ("Razer DeathAdder V3 HyperSpeed", 0x1F, ConnectionType.Wireless24G),
    0x00B3: ("Razer HyperPolling Wireless", 0x1F, ConnectionType.Wireless24G),
    0x00AA: ("Razer Basilisk V3 Pro", 0x1F, ConnectionType.Usb),
    0x00AB: ("Razer Basilisk V3 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00AF: ("Razer Cobra Pro", 0x1F, ConnectionType.Usb),
    0x00B0: ("Razer Cobra Pro", 0x1F, ConnectionType.Wireless24G),
    0x00AC: ("Razer Viper Mini SE", 0x1F, ConnectionType.Usb),
    0x00AD: ("Razer Viper Mini SE", 0x1F, ConnectionType.Wireless24G),
    0x00A7: ("Razer Naga V2 Pro", 0x1F, ConnectionType.Usb),
    0x00A8: ("Razer Naga V2 Pro", 0x1F, ConnectionType.Wireless24G),
    0x00B4: ("Razer Naga V2 HyperSpeed", 0x1F, ConnectionType.Wireless24G),
    0x007A: ("Razer Viper Ultimate", 0x3F, ConnectionType.Usb),
    0x007B: ("Razer Viper Ultimate", 0x3F, ConnectionType.Wireless24G),
    0x0086: ("Razer Basilisk Ultimate", 0x3F, ConnectionType.Usb),
    0x0088: ("Razer Basilisk Ultimate", 0x3F, ConnectionType.Wireless24G),
    0x0083: ("Razer Basilisk X HyperSpeed", 0x1F, ConnectionType.Wireless24G),
    0x007C: ("Razer DeathAdder V2 Pro", 0x3F, ConnectionType.Usb),
    0x007D: ("Razer DeathAdder V2 Pro", 0x3F, ConnectionType.Wireless24G),
    0x0094: ("Razer Orochi V2", 0x1F, ConnectionType.Wireless24G),
    0x0077: ("Razer Pro Click", 0x1F, ConnectionType.Wireless24G),
    0x009A: ("Razer Pro Click Mini", 0x1F, ConnectionType.Wireless24G),
}


def _kind(pid: int, name: str) -> DeviceKind:
    if pid in HEADSET_PIDS:
        return DeviceKind.Headset
    lowered = name.lower()
    if any(word in lowered for word in ("blackshark", "barracuda", "kraken", "nari", "kaira", "headset")):
        return DeviceKind.Headset
    if any(word in lowered for word in ("blackwidow", "deathstalker", "keyboard")):
        return DeviceKind.Keyboard
    return DeviceKind.Mouse


def _query(handle, tx: int, command: int) -> tuple[int, int] | None:
    packet = bytearray(91)
    packet[0] = 0x00
    packet[1] = 0x00
    packet[2] = tx
    packet[6] = 2
    packet[7] = 0x07
    packet[8] = command
    crc = 0
    for value in packet[3:89]:
        crc ^= value
    packet[89] = crc
    if not handle.set_feature(bytes(packet)):
        return None
    time.sleep(0.165)
    reply = bytearray(91)
    reply[0] = 0x00
    if not handle.get_feature(reply):
        return None
    status = reply[1]
    if status == 0x02 and reply[7] == 0x07 and reply[8] == command:
        return status, reply[10]
    if status in {0x01, 0x04, 0x05}:
        return status, 0
    return None


def _poll(device: HidDevice, transport) -> tuple[int | None, ChargeStatus] | None:
    if device.feature_len < 91:
        return None
    spec = KNOWN_PIDS.get(device.pid)
    tx_ids = spec[1] if spec else (0x1F, 0x3F, 0xFF)
    handle = transport.open_feature(device)
    batt_result = None
    working_tx = tx_ids[0]
    for tx in tx_ids:
        for attempt in range(3):
            result = _query(handle, tx, 0x80)
            if result is not None:
                batt_result = result
                working_tx = tx
                if result[0] == 0x02:
                    break
            if attempt + 1 < 3:
                time.sleep(0.12)
        if batt_result is not None and batt_result[0] == 0x02:
            break
    if batt_result is None:
        if spec is not None:
            return None, ChargeStatus.Sleeping
        return None
    status, raw = batt_result
    if status != 0x02 or (raw == 0 and _query(handle, working_tx, 0x84) != (0x02, 1)):
        return None, ChargeStatus.Sleeping
    charging = _query(handle, working_tx, 0x84) == (0x02, 1)
    percent = min(((raw * 100 + 127) // 255), 100)
    if charging:
        status_value = ChargeStatus.Full if percent >= 100 else ChargeStatus.Charging
    else:
        status_value = ChargeStatus.Discharging
    return percent, status_value


def poll(hid: list[HidDevice], existing: list[DeviceBattery], transport) -> list[DeviceBattery]:
    claimed = {d.container_id for d in existing if d.container_id}
    seen: set[str] = set()
    result: list[DeviceBattery] = []
    for device in hid:
        if device.vid != RAZER_VID or device.container_id in claimed:
            continue
        key = device.container_id or device.path
        if key in seen:
            continue
        spec = KNOWN_PIDS.get(device.pid)
        if spec is None and device.pid not in HEADSET_PIDS:
            continue
        name, _, connection = spec if spec else (
            device.product or f"Razer Wireless ({device.pid:04X})",
            (0xFF, 0x1F),
            ConnectionType.Wireless24G,
        )
        if device.pid in HEADSET_PIDS:
            name = device.product or HEADSET_PIDS[device.pid]
            connection = ConnectionType.Wireless24G
        parsed = _poll(device, transport)
        if parsed is None:
            continue
        percent, status = parsed
        seen.add(key)
        result.append(
            DeviceBattery.create(
                device.stable_id(f"razer:{device.pid:04x}"),
                name,
                _kind(device.pid, name),
                connection,
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result