from __future__ import annotations

from ..model import BatteryParts, ChargeStatus
from . import rfcomm

SERVICES = [
    rfcomm.GUID(
        0x96CC203E, 0x5068, 0x46AD, (0xB3, 0x2D, 0xE3, 0x16, 0xF5, 0xE0, 0x69, 0xBA)
    ),
    rfcomm.GUID(
        0x956C7B26, 0xD49A, 0x4BA8, (0xB0, 0x3F, 0xB1, 0x7D, 0x39, 0x3C, 0xB6, 0xE2)
    ),
]


def checksum(bytes_) -> int:
    return sum(bytes_) & 0xFF


def encode(kind: int, sequence: int, payload: bytes) -> bytes:
    content = bytearray([kind, sequence])
    content.extend(len(payload).to_bytes(4, "big"))
    content.extend(payload)
    content.append(checksum(content))
    frame = bytearray([0x3E])
    for byte in content:
        if 0x3C <= byte <= 0x3E:
            frame.extend((0x3D, byte & 0xEF))
        else:
            frame.append(byte)
    frame.append(0x3C)
    return bytes(frame)


def decode(frame: bytes):
    content = bytearray()
    it = iter(frame)
    for byte in it:
        if byte == 0x3D:
            escaped = next(it, None)
            if escaped is None or not (0x2C <= escaped <= 0x2E):
                return None
            content.append(escaped | 0x10)
        else:
            content.append(byte)
    if len(content) < 7:
        return None
    kind, sequence = content[0], content[1]
    if sequence > 1:
        return None
    payload_len = int.from_bytes(content[2:6], "big")
    if len(content) < 7 + payload_len:
        return None
    payload = content[6 : 6 + payload_len]
    sum_ = content[6 + payload_len]
    if payload_len != len(payload) or checksum(content[: len(content) - 1]) != sum_:
        return None
    return kind, sequence, payload


def take_frame(buffer: bytearray):
    while True:
        try:
            start = buffer.index(0x3E)
        except ValueError:
            buffer.clear()
            return None
        del buffer[:start]
        stop = None
        for index in range(1, len(buffer)):
            if buffer[index] in (0x3C, 0x3E):
                stop = index
                break
        if stop is None:
            return None
        if buffer[stop] == 0x3E:
            del buffer[:stop]
            continue
        decoded = decode(bytes(buffer[1:stop]))
        del buffer[: stop + 1]
        if decoded is not None:
            return decoded


class _Session:
    def __init__(self, socket, deadline) -> None:
        self.socket = socket
        self.sequence = 0
        self.buffer = bytearray()
        self.deadline = deadline

    def ask(self, command: bytes, response: int, match_type: bool):
        until = min(rfcomm._kernel32.GetTickCount64() + 800, self.deadline)
        if not self.socket.send_all(encode(0x0C, self.sequence, command), until):
            return None
        chunk = bytearray(512)
        for _ in range(32):
            decoded = take_frame(self.buffer)
            if decoded is not None:
                kind, sequence, payload = decoded
                if kind == 1 and not payload:
                    self.sequence = sequence
                elif kind == 0x0C:
                    if not self.socket.send_all(encode(1, sequence ^ 1, b""), until):
                        return None
                    if (
                        payload
                        and payload[0] == response
                        and (
                            not match_type
                            or len(payload) > 1
                            and payload[1] == command[1]
                        )
                    ):
                        return payload
            else:
                if len(self.buffer) >= 4096:
                    return None
                read = self.socket.receive(chunk, until)
                if read is None:
                    return None
                self.buffer.extend(chunk[:read])
        return None


def supported_types(payload: bytes):
    if len(payload) < 3 or payload[0] != 7 or payload[1] != 0:
        return None
    count = payload[2]
    entries = payload[3 : 3 + count * 2]
    types = []
    for i in range(0, len(entries), 2):
        entry = entries[i]
        mapped = {0x20: 0, 0x28: 8, 0x21: 1, 0x29: 9}.get(entry)
        if mapped is not None:
            types.append(mapped)
    types.sort(key=lambda kind: (kind % 2 == 0, kind < 8))
    deduped = []
    for kind in types:
        if kind not in deduped:
            deduped.append(kind)
    return deduped or None


def parse_battery(payload: bytes):
    if payload[0] not in (0x11, 0x23):
        return None
    state_index = payload[1]
    if state_index in (0, 8):
        if len(payload) < 4:
            return None
        level, state = payload[2], payload[3]
        if not (0 <= level <= 100 and state in (0, 1)):
            return None
        parts = None
        charging = state != 0
    elif state_index in (1, 9):
        if len(payload) < 6:
            return None
        l, lc, r, rc = payload[2], payload[3], payload[4], payload[5]

        def earbud(level, state):
            return (level, state == 1) if 1 <= level <= 100 else None

        parts = BatteryParts(left=earbud(l, lc), right=earbud(r, rc))
        result = parts.lowest_earbud()
        if result is None:
            return None
        level, charging = result
    else:
        return None
    status = (
        ChargeStatus.Full
        if charging and level == 100
        else ChargeStatus.Charging
        if charging
        else ChargeStatus.Discharging
    )
    return level, status, parts


def _read_case(session, request, response, parts, modern, until):
    for case_type in [0x0A, 0x02] if modern else [0x0A]:
        reply = session.ask(bytes([request, case_type]), response, True)
        if reply and len(reply) >= 4 and 1 <= reply[2] <= 100 and reply[3] in (0, 1):
            parts.case = (reply[2], reply[3] == 1)
            break


def read_current(address: int, earbuds: bool):
    with rfcomm.Winsock() as winsock:
        deadline = rfcomm._kernel32.GetTickCount64() + 3500
        socket = None
        for service in SERVICES:
            candidate = winsock.connect(
                address,
                service,
                min(rfcomm._kernel32.GetTickCount64() + 1000, deadline),
            )
            if candidate is not None:
                socket = candidate
                break
        if socket is None:
            return None
        try:
            session = _Session(socket, deadline)
            probe = session.ask(b"\x00\x00", 1, False)
            modern = probe is not None and len(probe) >= 8
            request, response = (0x22, 0x23) if modern else (0x10, 0x11)
            if modern:
                types_payload = session.ask(b"\x06\x00", 7, True)
                types = supported_types(types_payload) if types_payload else None
                if not types:
                    types = [1, 9] if earbuds else [0, 8]
            else:
                types = [1, 0] if earbuds else [0]
            for kind in types:
                reply = session.ask(bytes([request, kind]), response, True)
                if reply is None:
                    continue
                reading = parse_battery(reply)
                if reading is None:
                    continue
                level, status, parts = reading
                until = min(rfcomm._kernel32.GetTickCount64() + 800, deadline)
                _read_case(session, request, response, parts, modern, until)
                return level, status, parts
        finally:
            socket.close()
    return None


def read(address: int, name: str):
    import time as _time

    lower = name.strip().lower()
    model = lower.removeprefix("sony ")
    earbuds = model.startswith(("wf-", "linkbuds"))
    if not earbuds and not model.startswith(("wh-", "wi-", "mdr-")):
        return None
    now = _time.monotonic()
    cached = _SONY_CACHE.get(address)
    if cached is not None and now - cached[0] < 60:
        return cached[1]
    reading = read_current(address, earbuds)
    _SONY_CACHE[address] = (now, reading)
    return reading


_SONY_CACHE: dict[int, tuple[float, object]] = {}
