from __future__ import annotations

import ctypes
import logging
import math
import re
import sys
import time
from collections.abc import Sequence
from ctypes import wintypes
from dataclasses import dataclass
from fractions import Fraction
from types import TracebackType
from typing import Literal, Protocol

log = logging.getLogger(__name__)

DisplayControl = Literal["brightness", "contrast"]
BRIGHTNESS_STEP_POINTS = 5
COMMON_MONITOR_BRANDS = (
    "Acer",
    "AOC",
    "Apple",
    "ASUS",
    "BenQ",
    "Dell",
    "EIZO",
    "Gigabyte",
    "HP",
    "Huawei",
    "KTC",
    "Koorui",
    "Lenovo",
    "LG",
    "MSI",
    "NEC",
    "Panasonic",
    "Philips",
    "Samsung",
    "Sharp",
    "Sony",
    "TCL",
    "ViewSonic",
    "Xiaomi",
)
_MONITOR_BRAND_PATTERN = re.compile(
    r"(?<![A-Z0-9])(?:"
    + "|".join(re.escape(brand) for brand in COMMON_MONITOR_BRANDS)
    + r")(?![A-Z0-9])",
    re.IGNORECASE,
)


@dataclass(frozen=True)
class MonitorReading:
    brightness: int | None
    contrast: int | None
    brightness_error: str = ""
    contrast_error: str = ""


@dataclass(frozen=True)
class MonitorScaleResult:
    updated: dict[int, tuple[int, int]]
    errors: dict[int, str]


class VirtualControlPanel(Protocol):
    description: str


class MonitorControl(Protocol):
    vcp: VirtualControlPanel

    def __enter__(self) -> object: ...

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_value: BaseException | None,
        traceback: TracebackType | None,
    ) -> bool | None: ...

    def get_luminance(self) -> int: ...

    def set_luminance(self, value: int) -> None: ...

    def get_contrast(self) -> int: ...

    def set_contrast(self, value: int) -> None: ...

    def get_vcp_capabilities(self) -> dict[str, object]: ...


def _parse_edid_monitor_name(edid: bytes) -> str | None:
    for offset in range(54, min(len(edid), 126), 18):
        descriptor = edid[offset : offset + 18]
        if descriptor[:4] == b"\x00\x00\x00\xfc":
            name = descriptor[5:18].split(b"\n", 1)[0]
            decoded = " ".join(name.decode("ascii", errors="replace").split())
            return decoded or None
    return None


def _read_edid_monitor_name(device_id: str) -> str | None:
    parts = device_id.split("#")
    if len(parts) >= 3 and "DISPLAY" in parts[0].upper():
        device_name, instance = parts[1:3]
    else:
        parts = device_id.split("\\")
        if len(parts) < 3 or parts[0].upper() != "MONITOR":
            return None
        device_name, instance = parts[1:3]

    import winreg

    key_path = (
        rf"SYSTEM\CurrentControlSet\Enum\DISPLAY\{device_name}"
        rf"\{instance}\Device Parameters"
    )
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key_path) as key:
            edid, _ = winreg.QueryValueEx(key, "EDID")
    except FileNotFoundError:
        return None
    except OSError as exc:
        log.warning("Could not read the EDID for monitor %s: %s", device_id, exc)
        return None
    return _parse_edid_monitor_name(edid) if isinstance(edid, bytes) else None


def _windows_edid_model_names(expected_count: int) -> list[str | None]:
    if sys.platform != "win32":
        return [None] * expected_count

    class MonitorInfoEx(ctypes.Structure):
        _fields_ = [
            ("cbSize", wintypes.DWORD),
            ("rcMonitor", wintypes.RECT),
            ("rcWork", wintypes.RECT),
            ("dwFlags", wintypes.DWORD),
            ("szDevice", wintypes.WCHAR * 32),
        ]

    class DisplayDevice(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD),
            ("DeviceName", wintypes.WCHAR * 32),
            ("DeviceString", wintypes.WCHAR * 128),
            ("StateFlags", wintypes.DWORD),
            ("DeviceID", wintypes.WCHAR * 128),
            ("DeviceKey", wintypes.WCHAR * 128),
        ]

    user32 = ctypes.windll.user32
    dxva2 = ctypes.windll.dxva2
    model_names: list[str | None] = []
    errors: list[OSError] = []

    def visit_monitor(hmonitor, _hdc, _rect, _data):
        info = MonitorInfoEx()
        info.cbSize = ctypes.sizeof(info)
        if not user32.GetMonitorInfoW(hmonitor, ctypes.byref(info)):
            errors.append(ctypes.WinError())
            return False

        physical_count = wintypes.DWORD()
        if not dxva2.GetNumberOfPhysicalMonitorsFromHMONITOR(
            wintypes.HANDLE(hmonitor), ctypes.byref(physical_count)
        ):
            errors.append(ctypes.WinError())
            return False

        for device_index in range(physical_count.value):
            device = DisplayDevice()
            device.cb = ctypes.sizeof(device)
            if user32.EnumDisplayDevicesW(
                info.szDevice, device_index, ctypes.byref(device), 1
            ):
                model_names.append(_read_edid_monitor_name(device.DeviceID))
            else:
                model_names.append(None)
        return True

    callback_type = ctypes.WINFUNCTYPE(
        wintypes.BOOL,
        wintypes.HANDLE,
        wintypes.HDC,
        ctypes.POINTER(wintypes.RECT),
        wintypes.LPARAM,
    )
    callback = callback_type(visit_monitor)
    if not user32.EnumDisplayMonitors(0, 0, callback, 0):
        errors.append(ctypes.WinError())
    if errors:
        log.warning("Could not enumerate monitor EDID names: %s", errors[0])
        return [None] * expected_count
    if len(model_names) != expected_count:
        log.warning(
            "Windows monitor enumeration returned %s models for %s monitors",
            len(model_names),
            expected_count,
        )
        return [None] * expected_count
    return model_names


def _monitor_display_name(
    model: str, description: str, edid_model: str | None
) -> str:
    candidates = (model, description)
    brand_match = next(
        (
            match
            for candidate in candidates
            if candidate and (match := _MONITOR_BRAND_PATTERN.search(candidate))
        ),
        None,
    )
    if edid_model:
        if _MONITOR_BRAND_PATTERN.search(edid_model) or brand_match is None:
            return edid_model
        return f"{brand_match.group(0)} {edid_model}"

    if brand_match is not None:
        brand_candidate = brand_match.string
        if brand_candidate[brand_match.end() :].strip(" -_"):
            return brand_candidate
        other_model = next(
            (
                candidate
                for candidate in candidates
                if candidate
                and candidate != brand_candidate
                and candidate.casefold() != "generic pnp monitor"
                and _MONITOR_BRAND_PATTERN.search(candidate) is None
            ),
            "",
        )
        return f"{brand_candidate} {other_model}".strip()
    return model or description or "Monitor"


def cursor_position() -> tuple[int, int]:
    if sys.platform != "win32":
        raise OSError("Cursor-to-monitor mapping is currently supported on Windows")

    point = wintypes.POINT()
    if not ctypes.windll.user32.GetCursorPos(ctypes.byref(point)):
        raise ctypes.WinError()
    return point.x, point.y


def monitor_indices_at_point(
    monitors: Sequence[MonitorControl], x: int, y: int
) -> list[int]:
    if sys.platform != "win32":
        raise OSError("Cursor-to-monitor mapping is currently supported on Windows")

    user32 = ctypes.windll.user32
    dxva2 = ctypes.windll.dxva2
    physical_offset = 0
    selected: list[int] = []
    errors: list[OSError] = []

    def visit_monitor(hmonitor, _hdc, rect_pointer, _data):
        nonlocal physical_offset
        physical_count = wintypes.DWORD()
        if not dxva2.GetNumberOfPhysicalMonitorsFromHMONITOR(
            wintypes.HANDLE(hmonitor), ctypes.byref(physical_count)
        ):
            errors.append(ctypes.WinError())
            return False

        rect = rect_pointer.contents
        if rect.left <= x < rect.right and rect.top <= y < rect.bottom:
            selected.extend(
                range(physical_offset, physical_offset + physical_count.value)
            )
        physical_offset += physical_count.value
        return True

    callback_type = ctypes.WINFUNCTYPE(
        wintypes.BOOL,
        wintypes.HANDLE,
        wintypes.HDC,
        ctypes.POINTER(wintypes.RECT),
        wintypes.LPARAM,
    )
    callback = callback_type(visit_monitor)
    if not user32.EnumDisplayMonitors(0, 0, callback, 0):
        if errors:
            raise errors[0]
        raise ctypes.WinError()
    if errors:
        raise errors[0]
    if physical_offset != len(monitors):
        raise RuntimeError(
            "Windows display enumeration does not match monitorcontrol's monitor list"
        )
    if not selected:
        raise RuntimeError("No DDC/CI monitor was found under the cursor")
    return selected


def monitor_names(
    monitors: Sequence[MonitorControl],
    recoverable_errors: tuple[type[Exception], ...] = (
        OSError,
        UnicodeError,
        ValueError,
    ),
) -> list[str]:
    names: list[str] = []
    edid_models = _windows_edid_model_names(len(monitors))
    for index, monitor in enumerate(monitors, start=1):
        model = ""
        try:
            with monitor:
                reported_model = monitor.get_vcp_capabilities().get("model")
            if isinstance(reported_model, str):
                model = reported_model.strip()
        except recoverable_errors as exc:
            log.warning(
                "Could not read the DDC/CI model name for monitor %s: %s",
                index,
                exc,
            )
        description = monitor.vcp.description.strip()
        name = _monitor_display_name(
            model, description, edid_models[index - 1]
        )
        names.append(f"{name} · {index}")
    return names


READ_RETRIES = 3
READ_RETRY_DELAY = 0.12


def friendly_error(raw: str) -> str:
    lower = raw.lower()
    if "checksum" in lower or "-1071241845" in lower:
        return "DDC/CI read failed (checksum), try Refresh"
    if len(raw) > 60:
        return raw[:57] + "..."
    return raw


def _read_with_retry(read):
    last: Exception | None = None
    for attempt in range(READ_RETRIES + 1):
        try:
            return read()
        except Exception as exc:
            last = exc
            if attempt < READ_RETRIES:
                time.sleep(READ_RETRY_DELAY)
    assert last is not None
    raise last


def read_monitor_values(monitor: MonitorControl) -> MonitorReading:
    brightness = None
    contrast = None
    brightness_error = ""
    contrast_error = ""
    try:
        with monitor:
            try:
                brightness = _read_with_retry(monitor.get_luminance)
            except Exception as exc:
                brightness_error = friendly_error(str(exc))
                log.exception("Failed to read monitor brightness")
            try:
                contrast = _read_with_retry(monitor.get_contrast)
            except Exception as exc:
                contrast_error = friendly_error(str(exc))
                log.exception("Failed to read monitor contrast")
    except Exception as exc:
        brightness_error = brightness_error or friendly_error(str(exc))
        contrast_error = contrast_error or friendly_error(str(exc))
        log.exception("Failed to access monitor controls")
    return MonitorReading(
        brightness, contrast, brightness_error, contrast_error
    )


def set_monitor_value(
    monitors: Sequence[MonitorControl],
    index: int,
    control: DisplayControl,
    value: int,
) -> int:
    if not 0 <= index < len(monitors):
        raise IndexError(f"Monitor index out of range: {index}")
    value = max(0, min(100, int(value)))
    monitor = monitors[index]
    with monitor:
        if control == "brightness":
            monitor.set_luminance(value)
        else:
            monitor.set_contrast(value)
    return value


def scale_pair(
    brightness: int,
    contrast: int,
    direction: int,
    ratio: Fraction | None = None,
) -> tuple[int, int]:
    if direction not in (-1, 1):
        raise ValueError("Direction must be -1 or 1")
    brightness = max(0, min(100, int(brightness)))
    contrast = max(0, min(100, int(contrast)))
    updated_brightness = max(
        0, min(100, brightness + direction * BRIGHTNESS_STEP_POINTS)
    )
    if ratio is None and brightness > 0:
        ratio = Fraction(contrast, brightness)
    if ratio is None:
        return updated_brightness, contrast

    updated_contrast = _ratio_value(ratio, updated_brightness)
    return updated_brightness, max(0, min(100, updated_contrast))


def _ratio_value(ratio: Fraction, brightness: int) -> int:
    return math.floor(ratio * brightness + Fraction(1, 2))


def scale_monitors(
    monitors: Sequence[MonitorControl],
    indices: Sequence[int],
    direction: int,
    ratios: dict[int, Fraction] | None = None,
    recoverable_errors: tuple[type[Exception], ...] = (),
) -> MonitorScaleResult:
    updated: dict[int, tuple[int, int]] = {}
    errors: dict[int, str] = {}
    for index in indices:
        if not 0 <= index < len(monitors):
            raise IndexError(f"Monitor index out of range: {index}")
        monitor = monitors[index]
        try:
            with monitor:
                brightness = max(0, min(100, int(monitor.get_luminance())))
                contrast = max(0, min(100, int(monitor.get_contrast())))
                ratio = ratios.get(index) if ratios is not None else None
                if ratios is not None and ratio is not None:
                    expected_contrast = max(
                        0, min(100, _ratio_value(ratio, brightness))
                    )
                    if expected_contrast != contrast:
                        ratios.pop(index)
                        ratio = None
                if ratio is None and brightness > 0:
                    ratio = Fraction(contrast, brightness)
                    if ratios is not None:
                        ratios[index] = ratio
                brightness, contrast = scale_pair(
                    brightness, contrast, direction, ratio
                )
                monitor.set_luminance(brightness)
                monitor.set_contrast(contrast)
            updated[index] = (brightness, contrast)
        except recoverable_errors as exc:
            log.warning("Could not scale monitor %s: %s", index + 1, exc)
            errors[index] = str(exc)
    return MonitorScaleResult(updated, errors)
