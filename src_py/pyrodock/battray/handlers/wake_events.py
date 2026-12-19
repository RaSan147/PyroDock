from __future__ import annotations

import threading
import time
from collections.abc import Callable

from ..hid import HidDevice, Transport

RAIGOR_VID = 0x1EA7
MEETION_VID = 0x24AE


def supported(device: HidDevice) -> bool:
    key = (device.vid, device.pid, device.usage_page, device.usage, device.input_len)
    if (
        key[0] == RAIGOR_VID
        and key[1] in (0x0064, 0x0066)
        and key[2] == 0xFFB5
        and key[3] == 1
        and key[4] == 8
    ):
        return device.output_len == 8
    if (
        key[0] == MEETION_VID
        and key[1] in (0x1414, 0x1417)
        and key[2] == 0xFF00
        and key[3] == 2
        and key[4] in (13, 16, 19)
    ):
        return device.output_len == device.input_len
    return False


def status_event(device: HidDevice, data: bytes):
    if len(data) != device.input_len:
        return None
    if device.vid == RAIGOR_VID:
        if (
            len(data) == 8
            and data[0] == 0xB5
            and data[1] == 0x67
            and 1 <= data[7] <= 100
        ):
            return data[6], data[7]
        return None
    if device.vid == MEETION_VID:
        if (
            len(data) >= 9
            and data[0] == 7
            and (data[1] & 0x0F) == 0
            and 1 <= data[7] <= 2
            and 0 <= data[8] <= 100
        ):
            return data[7], data[8]
        return None
    return None


class Reader:
    def __init__(
        self,
        device: HidDevice,
        transport: Transport,
        notify: Callable[[HidDevice], None],
    ) -> None:
        self.device = device
        self._transport = transport
        self._notify = notify
        self._stop = False
        self._thread = threading.Thread(
            target=self._run, daemon=True, name="battray-hid-events"
        )

    def start(self) -> None:
        self._thread.start()

    def alive(self) -> bool:
        return self._thread.is_alive() and not self._stop

    def stop_reader(self) -> None:
        self._stop = True

    def _run(self) -> None:
        try:
            channel = self._transport.open_read(self.device)
        except OSError:
            return
        report = bytearray(self.device.input_len)
        last_event = None
        while not self._stop:
            length = channel.read_overlapped(report, 1250)
            if length is None:
                break
            status = status_event(self.device, bytes(report[:length]))
            if status is None:
                continue
            now = time.monotonic()
            changed = (
                last_event is None
                or last_event[0] != status
                or (now - last_event[1]) >= 20
            )
            last_event = (status, now)
            if changed:
                try:
                    self._notify(self.device)
                except Exception:  # noqa: S110, BLE001
                    pass


class Watchers:
    def __init__(self, transport: Transport) -> None:
        self._transport = transport
        self._readers: dict[str, Reader] = {}

    def reconcile(
        self, inventory: list[HidDevice], notify: Callable[[HidDevice], None]
    ) -> None:
        present = {device.path for device in inventory}
        self._readers = {
            path: reader
            for path, reader in self._readers.items()
            if reader.alive() and path in present
        }
        for device in inventory:
            if device.path in self._readers:
                continue
            if not supported(device):
                continue
            reader = Reader(device, self._transport, notify)
            reader.start()
            self._readers[device.path] = reader

    def supported_inventory(self, inventory: list[HidDevice]) -> list[HidDevice]:
        return [device for device in inventory if supported(device)]
