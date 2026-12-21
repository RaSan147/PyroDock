from __future__ import annotations

import time
from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import Any

_DEVICE_KINDS = {
    "mouse": "Mouse",
    "headset": "Headset",
    "gamepad": "Gamepad",
    "keyboard": "Keyboard",
    "speaker": "Speaker",
    "phone": "Phone",
    "bluetooth": "Bluetooth",
    "laptop": "Laptop",
    "ups": "Ups",
}

_CONNECTION_LABELS = {
    "Wireless24G": "2.4 GHz",
    "Bluetooth": "Bluetooth",
    "Usb": "USB",
    "Internal": "Internal",
    "PhoneLink": "Phone Link",
}

_CONNECTION_BY_LABEL = {value: key for key, value in _CONNECTION_LABELS.items()}

_STATUSES = {
    "Discharging",
    "Charging",
    "Full",
    "Sleeping",
    "Disconnected",
    "Paused",
    "Unknown",
}


class DeviceKind(str):
    Mouse = "Mouse"
    Headset = "Headset"
    Gamepad = "Gamepad"
    Keyboard = "Keyboard"
    Speaker = "Speaker"
    Phone = "Phone"
    Bluetooth = "Bluetooth"
    Laptop = "Laptop"
    Ups = "Ups"

    @classmethod
    def parse(cls, value: Any) -> DeviceKind:
        if isinstance(value, cls):
            return value
        key = str(value or "").strip().lower()
        name = _DEVICE_KINDS.get(key, str(value or "Unknown"))
        return cls(name)

    def json(self) -> str:
        return str(self)


class ConnectionType(str):
    Wireless24G = "Wireless24G"
    Bluetooth = "Bluetooth"
    Usb = "Usb"
    Internal = "Internal"
    PhoneLink = "PhoneLink"

    @classmethod
    def parse(cls, value: Any) -> ConnectionType:
        if isinstance(value, cls):
            return value
        key = str(value or "").strip()
        if key in _CONNECTION_LABELS:
            return cls(key)
        label = _CONNECTION_BY_LABEL.get(key)
        if label is not None:
            return cls(label)
        return cls("Unknown")

    def label(self) -> str:
        return _CONNECTION_LABELS.get(str(self), "Unknown")


class ChargeStatus(str):
    Discharging = "Discharging"
    Charging = "Charging"
    Full = "Full"
    Sleeping = "Sleeping"
    Disconnected = "Disconnected"
    Paused = "Paused"
    Unknown = "Unknown"

    @classmethod
    def parse(cls, value: Any) -> ChargeStatus:
        key = str(value or "Unknown")
        return cls(key if key in _STATUSES else "Unknown")

    def json(self) -> str:
        return str(self)


class BatteryEta:
    __slots__ = ("measured", "minutes")

    def __init__(self, minutes: int, measured: bool):
        self.minutes = max(0, int(minutes))
        self.measured = bool(measured)

    @classmethod
    def from_json(cls, value: Any) -> BatteryEta | None:
        if value is None:
            return None
        if isinstance(value, BatteryEta):
            return value
        minutes = int(value)
        return cls(minutes, measured=False)

    def json(self) -> dict[str, Any]:
        return {
            "minutes": self.minutes,
            "type": "measured" if self.measured else "estimated",
        }

    def __str__(self) -> str:
        return f"{self.minutes}m"


@dataclass
class BatteryParts:
    left: tuple[int, bool] | None = None
    right: tuple[int, bool] | None = None
    case: tuple[int, bool] | None = None

    @classmethod
    def parse(cls, value: Any) -> BatteryParts | None:
        if not isinstance(value, dict):
            return None
        return cls(
            _parse_part(value.get("left")),
            _parse_part(value.get("right")),
            _parse_part(value.get("case")),
        )

    def lowest_earbud(self) -> tuple[int, bool] | None:
        parts = [self.left, self.right]
        candidates = [part for part in parts if part is not None]
        if not candidates:
            return None
        return min(candidates, key=lambda part: (part[0], part[1]))

    def json(self) -> dict[str, Any] | None:
        if self.left is None and self.right is None and self.case is None:
            return None
        return {
            "left": list(self.left) if self.left is not None else None,
            "right": list(self.right) if self.right is not None else None,
            "case": list(self.case) if self.case is not None else None,
        }


def _parse_part(value: Any) -> tuple[int, bool] | None:
    if not isinstance(value, (list, tuple)) or len(value) < 2:
        return None
    percent = int(value[0])
    if percent < 0 or percent > 100:
        return None
    return percent, bool(value[1])


@dataclass
class DeviceBattery:
    id: str
    name: str
    kind: DeviceKind
    connection: ConnectionType
    percent: int | None
    status: ChargeStatus
    container_id: str | None = None
    eta_minutes: BatteryEta | None = None
    since_charge_mins: int | None = None
    battery_parts: BatteryParts | None = None
    history_points: list[int] = field(default_factory=list)
    last_seen: float = 0.0

    @classmethod
    def create(
        cls,
        device_id: str,
        name: str,
        kind: DeviceKind | str,
        connection: ConnectionType | str,
        percent: int | None,
        status: ChargeStatus | str,
        *,
        container_id: str | None = None,
        eta_minutes: BatteryEta | int | None = None,
        since_charge_mins: int | None = None,
        battery_parts: BatteryParts | None = None,
        history_points: Iterable[int] | None = None,
        last_seen: float | None = None,
    ) -> DeviceBattery:
        eta: BatteryEta | None = None
        if isinstance(eta_minutes, BatteryEta):
            eta = eta_minutes
        elif eta_minutes is not None:
            eta = BatteryEta(int(eta_minutes), measured=False)
        return cls(
            id=device_id,
            name=name,
            kind=kind if isinstance(kind, DeviceKind) else DeviceKind.parse(kind),
            connection=(
                connection
                if isinstance(connection, ConnectionType)
                else ConnectionType.parse(connection)
            ),
            percent=None if percent is None else max(0, min(100, int(percent))),
            status=(
                status
                if isinstance(status, ChargeStatus)
                else ChargeStatus.parse(status)
            ),
            container_id=container_id,
            eta_minutes=eta,
            since_charge_mins=since_charge_mins,
            battery_parts=battery_parts,
            history_points=list(history_points or []),
            last_seen=time.time() if last_seen is None else last_seen,
        )

    @classmethod
    def from_json(cls, value: Any) -> DeviceBattery | None:
        if not isinstance(value, dict):
            return None
        try:
            device_id = str(value.get("id") or "")
            name = str(value.get("name") or "")
            if not device_id or not name:
                return None
        except (TypeError, ValueError):
            return None
        eta = BatteryEta.from_json(value.get("eta_minutes"))
        if eta is not None and value.get("eta_type") in {"estimated", "measured"}:
            eta = BatteryEta(eta.minutes, value.get("eta_type") == "measured")
        return cls(
            id=device_id,
            name=name,
            kind=DeviceKind.parse(value.get("kind")),
            connection=ConnectionType.parse(value.get("connection")),
            percent=(
                None
                if value.get("percent") is None
                else max(0, min(100, int(value["percent"])))
            ),
            status=ChargeStatus.parse(value.get("status")),
            container_id=value.get("container_id"),
            eta_minutes=eta,
            since_charge_mins=(
                None
                if value.get("since_charge_minutes") is None
                else int(value["since_charge_minutes"])
            ),
            battery_parts=BatteryParts.parse(value.get("battery_parts")),
            history_points=[
                max(0, min(100, int(p)))
                for p in value.get("history_points", [])
                if isinstance(p, (int, float))
            ],
            last_seen=float(value.get("last_seen") or 0.0),
        )

    def json(self, updated: str | None = None, version: str = "0.0.0") -> str:
        import json

        devices = [self.json_dict(updated=updated, version=version)]
        return json.dumps(
            {"version": version, "updated": updated or "", "devices": devices},
            ensure_ascii=False,
            separators=(",", ":"),
        )

    def json_dict(self, updated: str | None = None, version: str = "0.0.0") -> dict[str, Any]:
        eta_minutes = self.eta_minutes.minutes if self.eta_minutes else None
        eta_type = (
            "measured"
            if self.eta_minutes and self.eta_minutes.measured
            else "estimated" if self.eta_minutes else None
        )
        return {
            "id": self.id,
            "name": self.name,
            "kind": str(self.kind),
            "connection": self.connection.label(),
            "percent": self.percent,
            "status": str(self.status),
            "eta_minutes": eta_minutes,
            "eta_type": eta_type,
            "since_charge_minutes": self.since_charge_mins,
            "battery_parts": self.battery_parts.json() if self.battery_parts else None,
            "history_points": list(self.history_points),
            "container_id": self.container_id,
            "last_seen": self.last_seen,
        }

    def has_stable_identity(self) -> bool:
        return not self.id.startswith("xinput:")

    def is_charging(self) -> bool:
        return self.status == "Charging"

    def is_inactive(self) -> bool:
        return self.status in {"Sleeping", "Disconnected", "Paused"}

    def is_sleeping(self) -> bool:
        return self.status == "Sleeping"


def normalize_device_name(name: str) -> str:
    value = name.strip().lower()
    suffixes = [
        " hyperpolling wireless dongle",
        " wireless dongle",
        " wireless receiver",
        " 4k dongle",
        " 8k dongle",
        " dongle",
        " receiver",
        " (wired)",
        " (wireless)",
        " (2.4g)",
        " 2.4g",
        " wired",
        " usb",
    ]
    changed = True
    while changed:
        changed = False
        for suffix in suffixes:
            if value.endswith(suffix):
                value = value[: -len(suffix)].strip()
                changed = True
    return value


def physical_id_hash(key: str) -> int:
    value = 0xCBF29CE484222325
    for byte in key.lower().encode("utf-8"):
        value ^= byte
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return value


def stable_id(model_id: str, physical_key: str) -> str:
    return f"{model_id}@{physical_id_hash(physical_key):016x}"


def _is_persistent(device_id: str) -> bool:
    return not device_id.startswith("xinput:")


def _priority(device: DeviceBattery) -> tuple[int, int, int, int]:
    awake = int(not device.is_inactive())
    charging = int(device.status in {"Charging", "Full"})
    has_percent = int(device.percent is not None)
    wired = int(device.connection == "Usb")
    return awake, charging, has_percent, wired


def _merge_readings(first: DeviceBattery, second: DeviceBattery) -> DeviceBattery:
    def has_detail(device: DeviceBattery) -> bool:
        return (
            not device.is_inactive()
            and device.battery_parts is not None
            and device.battery_parts.lowest_earbud() is not None
        )

    if (has_detail(second), _priority(second)) > (has_detail(first), _priority(first)):
        chosen, alternative = second, first
    else:
        chosen, alternative = first, second

    if not chosen.is_inactive() and not alternative.is_inactive() and alternative.battery_parts:
        parts = chosen.battery_parts or BatteryParts()
        if chosen.battery_parts is None:
            chosen.battery_parts = parts
        if parts.left is None:
            parts.left = alternative.battery_parts.left
        if parts.right is None:
            parts.right = alternative.battery_parts.right
        if parts.case is None:
            parts.case = alternative.battery_parts.case
        chosen.battery_parts = parts

    if has_detail(chosen) and chosen.battery_parts:
        lowest = chosen.battery_parts.lowest_earbud()
        if lowest is not None:
            percent, charging = lowest
            chosen.percent = percent
            if charging and percent == 100:
                chosen.status = "Full"
            elif charging:
                chosen.status = "Charging"
            elif chosen.status == "Unknown":
                chosen.status = "Unknown"
            else:
                chosen.status = "Discharging"
    return chosen


def deduplicate_physical_devices(devices: Iterable[DeviceBattery]) -> list[DeviceBattery]:
    by_id: dict[str, DeviceBattery] = {}
    for device in devices:
        same = by_id.get(device.id)
        if same is None:
            by_id[device.id] = device
        else:
            by_id[device.id] = _merge_readings(same, device)
    return list(by_id.values())


def assign_physical_ids(devices: list[DeviceBattery]) -> list[tuple[str, str]]:
    legacy_ids: list[tuple[str, str]] = []
    for device in devices:
        if "@" in device.id:
            legacy, instance = device.id.split("@", 1)
            if legacy.startswith("logitech:") and device.connection != "Bluetooth":
                slot = legacy.rsplit(":", 1)[-1]
                new_id = f"hid:{instance}:{slot}"
            else:
                new_id = f"hid:{instance}"
            legacy_ids.append((legacy, new_id))
            device.id = new_id
        elif device.container_id and device.id.startswith("bt:"):
            new_id = f"hid:{physical_id_hash(device.container_id):016x}"
            legacy_ids.append((device.id, new_id))
            device.id = new_id
    legacy_ids.sort()
    return list(dict.fromkeys(legacy_ids))


def is_persistent_device_id(device_id: str) -> bool:
    return _is_persistent(device_id)