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


def apply_backdrop(widget, style: str = "auto", acrylic_tint: str = "1e1e1ecc") -> str:
    if style == "auto":
        style = "mica" if _win_build() >= 22621 else "acrylic"

    hwnd = _hwnd(widget)

    if style == "mica":
        try:
            dark = ctypes.c_int(1)
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 20, ctypes.byref(dark), 4)
            backdrop = ctypes.c_int(2)
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 38, ctypes.byref(backdrop), 4)
            corner = ctypes.c_int(2)
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(corner), 4)
            return "mica"
        except Exception:
            pass

    if style == "solid":
        try:
            dark = ctypes.c_int(0)
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 20, ctypes.byref(dark), 4)
            return "solid"
        except Exception:
            pass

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
