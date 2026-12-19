from __future__ import annotations

from ..hid import HidChannel, HidDevice
from ..model import (
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
)
from .oem import _read_8bitdo, _read_flydigi


def _interrupt_query(
    channel: HidChannel,
    request: bytes,
    reply_size: int,
    timeout: int,
    parse,
):
    channel.flush_queue()
    if not channel.write_overlapped(request, 200):
        return None
    reply = bytearray(reply_size)
    length = channel.read_overlapped(reply, timeout)
    if length is None:
        return None
    return parse(bytes(reply[:length]))


def _parse_g7_pro(reply: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(reply) != 64 or reply[0] != 0x12 or reply[36] > 100:
        return None
    if all(byte == 0 for byte in reply[1:]):
        return None
    percent = reply[36]
    charging = bool(reply[35] & 1)
    if charging:
        return percent, ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
    return percent, ChargeStatus.Discharging


def _read_g7_pro(device: HidDevice, channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    if (device.usage_page, device.usage) != (0xFFF0, 0x0040):
        return None
    if (device.input_len, device.output_len) != (64, 64):
        return None
    request = bytearray(64)
    request[0:2] = bytes([0x0F, 0x0B])
    return _interrupt_query(
        channel,
        bytes(request),
        64,
        400,
        _parse_g7_pro,
    )


def _parse_cyclone2(reply: bytes) -> tuple[int | None, ChargeStatus] | None:
    if len(reply) != 64 or reply[0] != 0x12 or reply[36] > 100:
        return None
    if all(byte == 0 for byte in reply[1:5]):
        return None
    status = {0: ChargeStatus.Discharging, 2: ChargeStatus.Full}.get(
        reply[35], ChargeStatus.Charging
    )
    return reply[36], status


def _read_cyclone2(device: HidDevice, channel: HidChannel) -> tuple[int | None, ChargeStatus] | None:
    if (device.usage_page, device.usage) != (0xFFF0, 0x0040):
        return None
    if (device.input_len, device.output_len) != (64, 64):
        return None
    request = bytearray(64)
    request[0:2] = bytes([0x0F, 0xF2])
    return _interrupt_query(channel, bytes(request), 64, 400, _parse_cyclone2)


def _read_8bitdo_profile(
    device: HidDevice, channel: HidChannel, devices: list[HidDevice]
) -> tuple[int | None, ChargeStatus] | None:
    if device.vid != 0x2DC8 or device.product.lower().find("retro 87") >= 0:
        return None
    if device.pid not in {
        0x310B,
        0x6012,
        0x6013,
        0x202E,
        0x202F,
        0x301A,
        0x301B,
        0x310A,
        0x3012,
        0x3013,
        0x3109,
        0x6007,
        0x6009,
        0x6003,
        0x6006,
        0x6001,
        0x6101,
        0x6000,
        0x6100,
        0x3106,
    }:
        return None
    return _read_8bitdo(device, channel, devices)


def _read_flydigi_profile(
    device: HidDevice, channel: HidChannel, devices: list[HidDevice]
) -> tuple[int | None, ChargeStatus] | None:
    if device.vid != 0x37D7 or device.pid not in {0x2401, 0x2501, 0x2502}:
        return None
    return _read_flydigi(device, channel, devices)


def _name_for(device: HidDevice) -> str | None:
    if device.vid == 0x3537 and device.pid == 0x100B:
        return "GameSir Cyclone 2"
    if device.vid == 0x3537 and device.pid in {
        0x1035,
        0x10B7,
        0x10B9,
        0x10C5,
        0x10C7,
        0x10C9,
        0x10CB,
        0x10CD,
        0x10CE,
        0x10FD,
        0x10FE,
    }:
        return "GameSir G7 Pro 8K"
    if device.vid == 0x2DC8 and device.pid not in {
        0x202E,
        0x202F,
        0x301A,
        0x301B,
        0x310A,
        0x3012,
        0x3013,
        0x3109,
        0x6007,
        0x6009,
        0x6003,
        0x6006,
        0x6001,
        0x6101,
        0x6000,
        0x6100,
        0x3106,
    }:
        return None
    if device.vid == 0x37D7 and device.pid in {0x2401, 0x2501, 0x2502}:
        return {
            0x2401: "Flydigi Vader 5 Pro",
            0x2501: "Flydigi Apex 5",
            0x2502: "Flydigi Apex 6",
        }[device.pid]
    return None


def poll(
    hid: list[HidDevice], existing: list[DeviceBattery], transport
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
        name = _name_for(device)
        if name is None:
            continue
        if device.vid == 0x3537:
            channel = transport.open_rw_overlapped(device)
            if device.pid == 0x100B:
                parsed = _read_cyclone2(device, channel)
            else:
                parsed = _read_g7_pro(device, channel)
        else:
            channel = transport.open_rw_overlapped(device)
            parsed = (
                _read_8bitdo_profile(device, channel, hid)
                if device.vid == 0x2DC8
                else _read_flydigi_profile(device, channel, hid)
            )
        if parsed is None:
            continue
        percent, status = parsed
        result.append(
            DeviceBattery.create(
                device.stable_id(f"controller:{device.vid:04x}:{device.pid:04x}"),
                name,
                DeviceKind.Gamepad,
                connection_for(device, parsed),
                percent,
                status,
                container_id=device.container_id,
            )
        )
    return result


def connection_for(
    device: HidDevice, reading: tuple[int | None, ChargeStatus]
) -> ConnectionType:
    if device.vid == 0x3537:
        return ConnectionType.Usb if device.pid in {0x1035, 0x10B7, 0x10C7, 0x10C9, 0x10CB, 0x10CD, 0x10FD} else ConnectionType.Wireless24G
    if device.vid == 0x2DC8:
        return ConnectionType.Usb if device.pid == 0x3106 else ConnectionType.Wireless24G
    if device.vid == 0x37D7:
        return ConnectionType.Wireless24G
    return ConnectionType.Wireless24G