from __future__ import annotations

import ctypes
import sys


class _ACCENT_POLICY(ctypes.Structure):
    _fields_ = [
        ("AccentState", ctypes.c_int),
        ("AccentFlags", ctypes.c_int),
        ("GradientColor", ctypes.c_uint),
        ("AnimationId", ctypes.c_int),
    ]


class _WINCOMPATTRDATA(ctypes.Structure):
    _fields_ = [
        ("Attribute", ctypes.c_int),
        ("Data", ctypes.c_void_p),
        ("SizeOfData", ctypes.c_size_t),
    ]


def _hwnd(widget) -> int:
    return int(widget.winId())


def _win_build() -> int:
    try:
        return sys.getwindowsversion().build
    except Exception:
        return 0


def _set_dwm_attr(hwnd: int, attribute: int, value: int) -> bool:
    try:
        data = ctypes.c_int(value)
        ctypes.windll.dwmapi.DwmSetWindowAttribute(
            hwnd, attribute, ctypes.byref(data), 4
        )
        return True
    except Exception:
        return False


def _clear_acrylic(hwnd: int) -> None:
    try:
        policy = _ACCENT_POLICY(
            AccentState=0,
            AccentFlags=0,
            GradientColor=0,
            AnimationId=0,
        )
        data = _WINCOMPATTRDATA(
            Attribute=19,
            Data=ctypes.cast(ctypes.pointer(policy), ctypes.c_void_p),
            SizeOfData=ctypes.sizeof(policy),
        )
        ctypes.windll.user32.SetWindowCompositionAttribute(
            hwnd, ctypes.byref(data)
        )
    except Exception:
        pass


def apply_backdrop(widget, style: str = "auto", acrylic_tint: str = "1e1e1ecc") -> str:
    if style == "auto":
        style = "mica" if _win_build() >= 22621 else "acrylic"

    hwnd = _hwnd(widget)
    # Keep native Windows 11 rounded corners across all backdrop modes.
    _set_dwm_attr(hwnd, 33, 2)

    if style == "none":
        _clear_acrylic(hwnd)
        _set_dwm_attr(hwnd, 38, 1)
        return "none"

    if style == "mica":
        _clear_acrylic(hwnd)
        _set_dwm_attr(hwnd, 20, 1)
        _set_dwm_attr(hwnd, 38, 2)
        return "mica"

    if style == "solid":
        _clear_acrylic(hwnd)
        _set_dwm_attr(hwnd, 20, 0)
        _set_dwm_attr(hwnd, 38, 1)
        return "solid"

    _set_dwm_attr(hwnd, 38, 1)
    _apply_acrylic(hwnd, acrylic_tint)
    return "acrylic"


def _apply_acrylic(hwnd: int, tint: str) -> None:
    value = tint.lstrip("#")
    r = int(value[0:2], 16)
    g = int(value[2:4], 16)
    b = int(value[4:6], 16)
    a = int(value[6:8], 16)
    gradient = (a << 24) | (b << 16) | (g << 8) | r

    policy = _ACCENT_POLICY(
        AccentState=4,
        AccentFlags=2,
        GradientColor=gradient,
        AnimationId=0,
    )
    data = _WINCOMPATTRDATA(
        Attribute=19,
        Data=ctypes.cast(ctypes.pointer(policy), ctypes.c_void_p),
        SizeOfData=ctypes.sizeof(policy),
    )
    ctypes.windll.user32.SetWindowCompositionAttribute(hwnd, ctypes.byref(data))
