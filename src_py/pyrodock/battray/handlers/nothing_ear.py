from __future__ import annotations

from ..model import BatteryParts, ChargeStatus
from . import rfcomm

NT_LINK = rfcomm.GUID(
    0xAEAC4A03,
    0xDFF5,
    0x498F,
    (0x84, 0x3A, 0x34, 0x48, 0x7C, 0xF1, 0x33, 0xEB),
)


def crc(bytes_) -> int:
    value = 0xFFFF
    for byte in bytes_:
        value ^= byte
        for _ in range(8):
            value = (value >> 1) ^ 0xA001 if value & 1 else value >> 1
        value &= 0xFFFF
    return value


def parse_frames(stream: bytes):
    for offset in range(len(stream) - 1, -1, -1):
        frame = stream[offset:]
        if len(frame) < 10:
            continue
        if frame[0] != 0x55 or frame[1] != 0x60 or frame[2] != 1:
            continue
        op, group, size = frame[3], frame[4], frame[5]
        sequence = frame[7]
        if (op, group, sequence) not in ((7, 0xC0, 1), (1, 0xE0, sequence)):
            continue
        end = 8 + size
        if len(frame) < end + 2:
            continue
        if frame[end : end + 2] != crc(frame[:end]).to_bytes(2, "little"):
            continue
        count = frame[8]
        pairs = frame[9 : 9 + count * 2]
        parts = BatteryParts()
        for i in range(0, len(pairs), 2):
            side, packed = pairs[i], pairs[i + 1]
            level = packed & 0x7F
            if level > 100:
                continue
            reading = (level, packed & 0x80 != 0)
            if side == 2:
                parts.left = reading
            elif side == 3:
                parts.right = reading
            elif side == 4:
                parts.case = reading
        earbud = parts.lowest_earbud() or parts.case
        if earbud is None:
            continue
        percent, charging = earbud
        if not charging:
            status = ChargeStatus.Discharging
        elif percent == 100:
            status = ChargeStatus.Full
        else:
            status = ChargeStatus.Charging
        return percent, status, parts
    return None


def query(address: int):
    with rfcomm.Winsock() as winsock:
        deadline = rfcomm._kernel32.GetTickCount64() + 1800
        socket = winsock.connect(address, NT_LINK, deadline)
        if socket is None:
            return None
        try:
            request = bytearray([0x55, 0x60, 1, 7, 0xC0, 0, 0, 1, 0, 0])
            request[8:] = crc(request[:8]).to_bytes(2, "little")
            if not socket.send_all(bytes(request), deadline):
                return None
            received = bytearray()
            chunk = bytearray(512)
            while len(received) < 4096:
                length = socket.receive(chunk, deadline)
                if length is None:
                    break
                received.extend(chunk[:length])
                parsed = parse_frames(bytes(received))
                if parsed is not None:
                    return parsed
        finally:
            socket.close()
    return None


def read(address: int, name: str):
    normalized = name.strip().lower()
    if not (
        any(
            normalized.startswith(prefix)
            for prefix in ("nothing ear", "ear (", "cmf buds")
        )
        or normalized == "ear"
    ):
        return None
    return query(address)
