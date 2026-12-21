from __future__ import annotations

import logging
import time
from pathlib import Path
from typing import Any

from .handlers import (
    asus,
    bluetooth,
    community,
    compx,
    controllers,
    corsair,
    hyperx,
    logitech,
    meetion,
    oem,
    phone_link,
    power,
    razer,
    sonix,
    sony,
    standard_hid,
    steelseries,
    vendor_gamepads,
    wake_events,
)
from .hid import HidDevice, Transport
from .history import BatteryHistory
from .model import (
    DeviceBattery,
    assign_physical_ids,
    deduplicate_physical_devices,
    is_persistent_device_id,
)

log = logging.getLogger(__name__)


class DevicePoller:
    def __init__(
        self,
        history: BatteryHistory | None = None,
        history_path: Path | None = None,
    ) -> None:
        if history is not None:
            self.history = history
        elif history_path is not None:
            self.history = BatteryHistory.load(history_path)
        else:
            self.history = BatteryHistory()
        self.last_known: dict[str, DeviceBattery] = {}
        self.last_observed: dict[str, DeviceBattery] = {}
        self.wake_inventory: list[HidDevice] = []

    def poll_all(
        self,
        transport: Transport,
        include_system_power: bool = True,
        paused: dict[str, str] | None = None,
    ) -> list[DeviceBattery]:
        paused = paused or {}
        blocked: set[str] = set(paused)
        try:
            hid = transport.enumerate()
        except Exception:
            log.exception("HID enumeration failed")
            hid = []
        self.wake_inventory = [device for device in hid if wake_events.supported(device)]
        devices: list[DeviceBattery] = []
        steps: list[tuple[str, Any]] = [
            ("Razer", lambda: razer.poll(hid, devices, transport)),
            ("ASUS", lambda: asus.poll(hid, devices, transport)),
            ("OEM", lambda: oem.poll(hid, devices, transport)),
            ("SONiX", lambda: sonix.poll(hid, devices, transport)),
            ("CompX", lambda: compx.poll(hid, devices, transport)),
            ("SteelSeries", lambda: steelseries.poll(hid, devices, transport)),
            ("Corsair", lambda: corsair.poll(hid, devices, transport)),
            ("HyperX", lambda: hyperx.poll(hid, devices, transport)),
            ("Sony", lambda: sony.poll(hid, devices, transport)),
            ("Logitech", lambda: logitech.poll(hid, devices, transport)),
            ("Meetion", lambda: meetion.poll(hid, devices, transport)),
            ("Community", lambda: community.poll(hid, devices, transport)),
            ("Bluetooth", lambda: bluetooth.poll_bluetooth(blocked)),
            ("USB power", lambda: power.poll(hid, devices, transport, include_system_power)),
            ("Vendor gamepads", lambda: vendor_gamepads.poll(hid, devices, transport)),
            ("Controllers", lambda: controllers.poll(hid, devices, transport)),
            ("Standard HID", lambda: standard_hid.poll(hid, devices, transport)),
            ("Phone Link", phone_link.poll),
        ]
        for label, step in steps:
            try:
                result = step()
            except Exception:
                log.exception("%s poll failed", label)
                continue
            if result:
                devices.extend(result)

        for device_id, name in paused.items():
            if not is_persistent_device_id(device_id):
                continue
            existing = self.last_observed.get(device_id)
            if existing is None:
                existing = DeviceBattery.create(
                    device_id, name, "Bluetooth", "Bluetooth", None, "Paused"
                )
            paused_device = DeviceBattery.create(
                device_id,
                existing.name or name,
                existing.kind,
                existing.connection,
                existing.percent,
                "Paused",
                container_id=existing.container_id,
                eta_minutes=None,
                since_charge_mins=None,
                history_points=list(existing.history_points),
                last_seen=existing.last_seen,
            )
            devices.append(paused_device)

        devices = deduplicate_physical_devices(devices)
        assign_physical_ids(devices)
        connected_hid_container_ids = {
            d.container_id
            for d in devices
            if d.container_id
            and d.connection != "Bluetooth"
            and not d.is_inactive()
        }
        devices = [
            device
            for device in devices
            if not (
                device.connection == "Bluetooth"
                and device.status == "Disconnected"
                and device.container_id in connected_hid_container_ids
            )
        ]
        devices = [
            device
            for device in devices
            if not (is_persistent_device_id(device.id) and device.id in paused)
        ]

        now = int(time.time())
        for device in devices:
            if device.status == "Sleeping" and device.percent is None:
                previous = self.last_known.get(device.id)
                if previous is not None and previous.percent is not None:
                    device.percent = previous.percent
                else:
                    cached = self.history.last_known_percent(
                        f"device:{device.id}", now, 24 * 3600
                    )
                    if cached is not None:
                        device.percent = cached
            if device.status == "Paused" or not device.has_stable_identity():
                continue
            key = f"device:{device.id}"
            eta, since, spark = self.history.record_and_compute(
                key,
                device.kind,
                device.name,
                now,
                device.percent,
                device.status,
            )
            device.eta_minutes = eta
            device.since_charge_mins = since
            device.history_points = spark[-12:]
            self.last_known[device.id] = device

        for device in devices:
            if device.status != "Paused":
                self.last_observed[device.id] = device

        devices.sort(key=lambda device: (str(device.kind), device.name.lower(), device.id))
        return devices

    def latest_stats(self) -> dict[str, dict[str, Any]]:
        return {}

    def flush_history(self) -> None:
        now = int(time.time())
        self.history.save_if_needed(now, True)