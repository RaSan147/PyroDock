from __future__ import annotations

from ..model import BatteryParts
from . import rfcomm

SAMSUNG_SPP = rfcomm.GUID(
    0x2E73A4AD,
    0x332D,
    0x41FC,
    (0x90, 0xE2, 0x16, 0xBE, 0xF0, 0x65, 0x23, 0xF2),
)
STANDARD_SPP = rfcomm.GUID(
    0x00001101,
    0x0000,
    0x1000,
    (0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB),
)
ORIGINAL_SPP = rfcomm.GUID(
    0x00001102,
    0x0000,
    0x1000,
    (0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB),
)


def crc(bytes_) -> int:
    value = 0
    for byte in bytes_:
        value ^= byte << 8
        for _ in range(8):
            value = (value << 1) ^ 0x1021 if value & 0x8000 else value << 1
        value &= 0xFFFF
    return value


def parse_frames(stream: bytes, legacy: bool) -> BatteryParts | None:
    start, end = (0xFE, 0xEE) if legacy else (0xFD, 0xDD)
    for offset in range(len(stream) - 1, -1, -1):
        frame = stream[offset:]
        if len(frame) < 6:
            continue
        head, low, high = frame[0], frame[1], frame[2]
        rest = frame[3:]
        if head != start:
            continue
        header = high if legacy else int.from_bytes(bytes([low, high]), "little")
        length = header & 0x03FF
        if length < 6 or header & 0x2000:
            continue
        if len(rest) < length + 1 or rest[length] != end:
            continue
        payload = rest[: length - 2]
        if crc(payload) != int.from_bytes(rest[length - 2 : length], "little"):
            continue
        if payload[:1] == b"\x60" and len(payload) >= 4:
            left, right = payload[2], payload[3]
            case = payload[7] if len(payload) >= 8 else None
        elif payload[:1] == b"\x61" and len(payload) >= 5:
            left, right = payload[3], payload[4]
            case = payload[8] if len(payload) >= 9 else None
        else:
            continue

        def level(value):
            return (value, False) if 1 <= value <= 100 else None

        parts = BatteryParts(left=level(left), right=level(right))
        if not legacy and case is not None:
            parts.case = level(case)
        if parts.lowest_earbud() is not None or (not legacy and parts.case is not None):
            return parts
    return None


def read_current(address: int, name: str) -> BatteryParts | None:
    with rfcomm.Winsock() as winsock:
        deadline = rfcomm._kernel32.GetTickCount64() + 2650
        lowered = name.strip().lower()
        if lowered == "galaxy buds" or lowered.startswith("galaxy buds ("):
            services = [
                (ORIGINAL_SPP, True),
                (STANDARD_SPP, False),
                (SAMSUNG_SPP, False),
            ]
        else:
            services = [
                (SAMSUNG_SPP, False),
                (STANDARD_SPP, False),
                (ORIGINAL_SPP, True),
            ]
        for service, legacy in services:
            socket = winsock.connect(address, service, deadline)
            if socket is None:
                continue
            try:
                packets = bytearray()
                chunk = bytearray(512)
                while len(packets) < 4096:
                    received = socket.receive(chunk, deadline)
                    if received is None:
                        break
                    packets.extend(chunk[:received])
                    parsed = parse_frames(bytes(packets), legacy)
                    if parsed is not None:
                        return parsed
            finally:
                socket.close()
    return None


def read(address: int, name: str) -> BatteryParts | None:
    if "galaxy buds" not in name.strip().lower():
        return None
    return read_current(address, name)
