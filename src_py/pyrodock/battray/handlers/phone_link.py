from __future__ import annotations

import json
import os
import time
from pathlib import Path

from ..model import (
    ChargeStatus,
    ConnectionType,
    DeviceBattery,
    DeviceKind,
    physical_id_hash,
)

CARD_PATH = (
    r"Packages\Microsoft.YourPhone_8wekyb3d8bbwe\LocalState\StartMenu\StartMenuCompanion.json"
)
MAX_CARD_BYTES = 256 * 1024


def _parse_tooltip(text: str, locale: str) -> tuple[int, ChargeStatus] | None:
    if locale == "ja":
        prefix, expected = "バッテリー 残量 ", ""
    else:
        prefix, expected = "Battery ", " remaining"
    if not text.startswith(prefix):
        return None
    rest = text[len(prefix) :]
    digits, separator, tail = rest.partition("%")
    if not separator or not digits.isdigit() or len(digits) > 3:
        return None
    percent = int(digits)
    if percent > 100:
        return None
    if locale == "en":
        if tail == " remaining, charging":
            return percent, ChargeStatus.Full if percent == 100 else ChargeStatus.Charging
        if tail == expected:
            return percent, ChargeStatus.Discharging
        return None
    if tail == expected:
        return percent, ChargeStatus.Unknown
    return None


def _collect(node: object, locale: str, values: list[tuple[int, ChargeStatus]]) -> None:
    if isinstance(node, list):
        for child in node:
            _collect(child, locale, values)
        return
    if not isinstance(node, dict):
        return
    kind = node.get("type")
    if kind is not None and kind not in {
        "AdaptiveCard",
        "Container",
        "ColumnSet",
        "Column",
        "TextBlock",
        "Image",
    }:
        return
    tooltip = node.get("tooltip")
    text = node.get("text")
    parsed_tooltip = _parse_tooltip(tooltip, locale) if isinstance(tooltip, str) else None
    if parsed_tooltip is not None and isinstance(text, str) and text == f"{parsed_tooltip[0]}%":
        values.append(parsed_tooltip)
    for field in ("body", "items", "columns"):
        if field in node:
            _collect(node[field], locale, values)


def _parse_card(text: str) -> tuple[str, int, ChargeStatus] | None:
    text = text.lstrip("\ufeff")
    try:
        card = json.loads(text)
    except (TypeError, ValueError, json.JSONDecodeError):
        return None
    if not isinstance(card, dict):
        return None
    speak = card.get("speak")
    if not isinstance(speak, str):
        return None
    for suffix, locale in (
        (" - Connected to your PC", "en"),
        (" - PC に接続しました", "ja"),
    ):
        if not speak.endswith(suffix):
            continue
        name = speak[: -len(suffix)].strip()
        if not name or len(name) > 256 or any(ord(character) < 32 for character in name):
            return None
        values: list[tuple[int, ChargeStatus]] = []
        _collect(card, locale, values)
        if not values:
            return None
        first = values[0]
        if all(value == first for value in values):
            return name, first[0], first[1]
    return None


def poll() -> DeviceBattery | None:
    local = os.environ.get("LOCALAPPDATA")
    if not local:
        return None
    path = Path(local) / CARD_PATH
    try:
        metadata = path.stat()
        if metadata.st_size > MAX_CARD_BYTES:
            return None
        if time.time() - metadata.st_mtime > 3 * 3600:
            return None
        parsed = _parse_card(path.read_text("utf-8-sig"))
    except (OSError, UnicodeError):
        return None
    if parsed is None:
        return []
    name, percent, status = parsed
    return [
        DeviceBattery.create(
            f"phonelink:{physical_id_hash(name):016x}",
            name,
            DeviceKind.Phone,
            ConnectionType.PhoneLink,
            percent,
            status,
        )
    ]