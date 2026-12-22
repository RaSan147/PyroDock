from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Literal

from PySide6.QtCore import Qt
from PySide6.QtGui import QFontDatabase, QGuiApplication

_FONT_DIR = Path(__file__).resolve().parents[1] / "assets" / "fonts"
_plex_loaded = False

def load_plex() -> None:
    global _plex_loaded
    if _plex_loaded:
        return
    for name in ("IBMPlexSans-Regular.ttf", "IBMPlexSans-Medium.ttf"):
        path = _FONT_DIR / name
        if path.is_file():
            QFontDatabase.addApplicationFont(str(path))
    _plex_loaded = True

PLEX_FAMILY = '"IBM Plex Sans", "Segoe UI", sans-serif'

ThemePreference = Literal["system", "dark", "light"]
BackdropPreference = Literal["hyperglass", "mica", "acrylic", "solid"]
AccentPreference = Literal["blue", "violet", "emerald", "amber", "rose"]


@dataclass(frozen=True)
class Theme:
    name: str
    label: str
    dark: bool
    bg: str
    surface: str
    surface_alt: str
    surface_hover: str
    text: str
    text_secondary: str
    text_muted: str
    border: str
    border_strong: str


THEMES: dict[str, Theme] = {
    "dark": Theme(
        name="dark",
        label="Dark",
        dark=True,
        bg="#0f0f0f",
        surface="#141414",
        surface_alt="#171717",
        surface_hover="#242424",
        text="#f2f2f2",
        text_secondary="#a3a3a3",
        text_muted="#6b6b6b",
        border="rgba(255, 255, 255, 0.09)",
        border_strong="rgba(255, 255, 255, 0.16)",
    ),
    "light": Theme(
        name="light",
        label="Light",
        dark=False,
        bg="#eef1f6",
        surface="#ffffff",
        surface_alt="#f3f5f9",
        surface_hover="#e8ecf3",
        text="#141821",
        text_secondary="#374151",
        text_muted="#5b6472",
        border="rgba(15, 23, 42, 0.09)",
        border_strong="rgba(15, 23, 42, 0.16)",
    ),
}

THEME_CHOICES: tuple[tuple[str, str], ...] = (
    ("system", "System"),
    ("dark", THEMES["dark"].label),
    ("light", THEMES["light"].label),
)

BACKDROP_CHOICES: tuple[tuple[str, str], ...] = (
    ("hyperglass", "HyperGlass"),
    ("mica", "Mica"),
    ("acrylic", "Acrylic"),
    ("solid", "Solid"),
    ("none", "None"),
)

ACCENTS: dict[str, str] = {
    "blue": "#60a5fa",
    "violet": "#a78bfa",
    "emerald": "#34d399",
    "amber": "#fbbf24",
    "rose": "#fb7185",
}

ACCENT_CHOICES: tuple[tuple[str, str], ...] = tuple(
    (name, name.capitalize()) for name in ACCENTS
)


def _rgb(hex_color: str) -> tuple[int, int, int]:
    value = hex_color.lstrip("#")
    if len(value) == 3:
        value = "".join(char * 2 for char in value)
    return int(value[0:2], 16), int(value[2:4], 16), int(value[4:6], 16)


def rgba(hex_color: str, alpha: float) -> str:
    r, g, b = _rgb(hex_color)
    return f"rgba({r}, {g}, {b}, {alpha})"


def _alpha(hex_color: str, alpha: float) -> str:
    return rgba(hex_color, alpha)


def _luminance(hex_color: str) -> float:
    r, g, b = _rgb(hex_color)
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0


def _system_dark() -> bool:
    try:
        hints = QGuiApplication.styleHints()
        scheme = hints.colorScheme()
        return scheme == Qt.ColorScheme.Dark
    except Exception:
        return True


def resolve_theme(preference: str) -> Theme:
    if preference == "system":
        return THEMES["dark"] if _system_dark() else THEMES["light"]
    return THEMES.get(preference, THEMES["dark"])


def _palette(theme: Theme, accent_hex: str) -> dict[str, object]:
    dark = theme.dark
    if dark:
        tile_bg = rgba("#ffffff", 0.045)
        tile_bg_hover = rgba("#ffffff", 0.075)
        tile_bg_active = rgba("#ffffff", 0.10)
        icon_bg = rgba("#ffffff", 0.055)
        input_bg = rgba("#ffffff", 0.05)
        list_bg = rgba("#ffffff", 0.025)
        scrollbar = rgba("#ffffff", 0.18)
        scrollbar_hover = rgba("#ffffff", 0.34)
        divider = rgba("#ffffff", 0.09)
    else:
        tile_bg = rgba("#0f172a", 0.035)
        tile_bg_hover = rgba("#0f172a", 0.06)
        tile_bg_active = rgba("#0f172a", 0.09)
        icon_bg = rgba("#0f172a", 0.045)
        input_bg = rgba("#ffffff", 0.72)
        list_bg = rgba("#0f172a", 0.02)
        scrollbar = rgba("#0f172a", 0.22)
        scrollbar_hover = rgba("#0f172a", 0.4)
        divider = rgba("#0f172a", 0.1)

    return {
        "TEXT_PRIMARY": theme.text,
        "TEXT_SECONDARY": theme.text_secondary,
        "TEXT_MUTED": theme.text_muted,
        "SUCCESS": "#34d399" if dark else "#0f9d63",
        "WARNING": "#fbbf24" if dark else "#b7791f",
        "DANGER": "#f87171" if dark else "#d64545",
        "ACCENT": accent_hex,
        "ACCENT_SOFT": rgba(accent_hex, 0.16),
        "ON_ACCENT": "#111318" if _luminance(accent_hex) > 0.62 else "#ffffff",
        "BG": theme.bg,
        "SURFACE": theme.surface,
        "SURFACE_ALT": theme.surface_alt,
        "SURFACE_HOVER": theme.surface_hover,
        "BORDER": theme.border,
        "BORDER_STRONG": theme.border_strong,
        "TILE_BG": tile_bg,
        "TILE_BG_HOVER": tile_bg_hover,
        "TILE_BG_ACTIVE": tile_bg_active,
        "TILE_BORDER": rgba("#ffffff", 0.07) if dark else rgba("#0f172a", 0.07),
        "ICON_BG": icon_bg,
        "ICON_BORDER": rgba("#ffffff", 0.09) if dark else rgba("#0f172a", 0.1),
        "DIALOG_BG": theme.surface,
        "DIALOG_BORDER": theme.border_strong,
        "INPUT_BG": input_bg,
        "INPUT_BORDER": rgba("#ffffff", 0.12) if dark else rgba("#0f172a", 0.14),
        "INPUT_BG_FOCUS": rgba("#ffffff", 0.08) if dark else rgba("#ffffff", 1.0),
        "MENU_BG": theme.surface_alt,
        "LIST_BG": list_bg,
        "SCROLLBAR": scrollbar,
        "SCROLLBAR_HOVER": scrollbar_hover,
        "DIVIDER": divider,
        "GRID": rgba("#ffffff", 0.10) if dark else rgba("#0f172a", 0.08),
        "POPUP_BG": theme.surface_alt,
        "POPUP_BORDER": theme.border_strong,
        "STATUS": {
            "success": "#34d399" if dark else "#0f9d63",
            "warning": "#fbbf24" if dark else "#b7791f",
            "danger": "#f87171" if dark else "#d64545",
            "accent": accent_hex,
            "muted": theme.text_muted,
        },
    }


class Colors:
    TEXT_PRIMARY = "#f2f2f2"
    TEXT_SECONDARY = "#a3a3a3"
    TEXT_MUTED = "#6b6b6b"

    SUCCESS = "#34d399"
    WARNING = "#fbbf24"
    DANGER = "#f87171"
    ACCENT = "#60a5fa"

    ACCENT_SOFT = "rgba(96, 165, 250, 0.16)"
    ON_ACCENT = "#ffffff"

    BG = "#0f0f0f"
    SURFACE = "#141414"
    SURFACE_ALT = "#171717"
    SURFACE_HOVER = "#242424"
    BORDER = "rgba(255, 255, 255, 0.09)"
    BORDER_STRONG = "rgba(255, 255, 255, 0.16)"

    TILE_BG = "rgba(255, 255, 255, 0.045)"
    TILE_BG_HOVER = "rgba(255, 255, 255, 0.075)"
    TILE_BG_ACTIVE = "rgba(255, 255, 255, 0.10)"
    TILE_BORDER = "rgba(255, 255, 255, 0.07)"

    ICON_BG = "rgba(255, 255, 255, 0.055)"
    ICON_BORDER = "rgba(255, 255, 255, 0.09)"

    DIALOG_BG = "#141414"
    DIALOG_BORDER = "rgba(255, 255, 255, 0.16)"
    INPUT_BG = "rgba(255, 255, 255, 0.05)"
    INPUT_BORDER = "rgba(255, 255, 255, 0.12)"
    INPUT_BG_FOCUS = "rgba(255, 255, 255, 0.08)"
    MENU_BG = "#171717"
    LIST_BG = "rgba(255, 255, 255, 0.025)"
    SCROLLBAR = "rgba(255, 255, 255, 0.18)"
    SCROLLBAR_HOVER = "rgba(255, 255, 255, 0.34)"
    DIVIDER = "rgba(255, 255, 255, 0.09)"
    GRID = "rgba(255, 255, 255, 0.10)"
    POPUP_BG = "#171717"
    POPUP_BORDER = "rgba(255, 255, 255, 0.16)"

    STATUS = {
        "success": SUCCESS,
        "warning": WARNING,
        "danger": DANGER,
        "accent": ACCENT,
        "muted": TEXT_MUTED,
    }


def apply_theme_colors(
    theme_preference: str = "dark",
    accent_preference: str = "blue",
) -> tuple[Theme, str]:
    theme = resolve_theme(theme_preference)
    accent_hex = ACCENTS.get(accent_preference, ACCENTS["blue"])
    palette = _palette(theme, accent_hex)
    for key, value in palette.items():
        setattr(Colors, key, value)
    return theme, accent_hex


def bg_with_alpha(hex_color: str, alpha: float) -> str:
    value = hex_color.lstrip("#")
    if len(value) == 3:
        value = "".join(char * 2 for char in value)
    return f"#{value}{max(0, min(255, round(alpha * 255))):02x}"


_STYLESHEET_CACHE: dict[tuple[float, bool, str], str] = {}


def _stylesheet_cache_key(
    opacity: float, animations: bool, backdrop: str
) -> tuple[float, bool, str]:
    return (round(opacity, 3), bool(animations), backdrop)


def _clear_stylesheet_cache() -> None:
    _STYLESHEET_CACHE.clear()


def build_stylesheet(
    opacity: float = 0.86,
    animations: bool = True,
    backdrop: str = "mica",
) -> str:
    key = _stylesheet_cache_key(opacity, animations, backdrop)
    cached = _STYLESHEET_CACHE.get(key)
    if cached is not None:
        return cached
    root_alpha = max(0.35, min(1.0, opacity))
    if backdrop == "none":
        root_bg = Colors.BG
    elif backdrop == "solid":
        root_bg = rgba(Colors.BG, root_alpha)
    else:
        root_bg = rgba(Colors.BG, max(0.75, root_alpha))
    stylesheet = f"""
* {{
    color: {Colors.TEXT_PRIMARY};
    font-family: "Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif;
    selection-background-color: {Colors.ACCENT_SOFT};
}}
QWidget#Root {{
    background: transparent;
    border: none;
}}
QWidget#SettingsPanel {{
    background: transparent;
}}
QFrame#Tile {{
    background-color: {Colors.TILE_BG};
    border: 1px solid {Colors.TILE_BORDER};
    border-radius: 11px;
}}
QFrame#Tile:hover {{
    background-color: {Colors.TILE_BG_HOVER};
    border: 1px solid {Colors.BORDER_STRONG};
}}
QPushButton {{
    background-color: {Colors.TILE_BG_ACTIVE};
    border: 1px solid {Colors.BORDER};
    border-radius: 7px;
    padding: 3px 8px;
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton:hover {{
    background-color: {Colors.TILE_BG_ACTIVE};
    border: 1px solid {Colors.BORDER_STRONG};
}}
QPushButton:pressed {{
    background-color: {Colors.ACCENT_SOFT};
}}
QPushButton#ActionButton {{
    background: {Colors.TILE_BG};
    border: 1px solid {Colors.TILE_BORDER};
    border-radius: 7px;
    color: {Colors.TEXT_SECONDARY};
}}
QPushButton#ActionButton:hover {{
    background: {Colors.TILE_BG_HOVER};
    border: 1px solid {Colors.BORDER_STRONG};
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton#ActionButton:pressed {{
    background: {Colors.ACCENT_SOFT};
}}
QPushButton#Pill {{
    background: {Colors.TILE_BG};
    border: 1px solid {Colors.TILE_BORDER};
    border-radius: 12px;
    padding: 2px 8px 2px 7px;
    color: {Colors.TEXT_PRIMARY};
    font-family: {PLEX_FAMILY};
    font-size: 10px;
    font-weight: 400;
    text-align: left;
}}
QPushButton#Pill:hover {{
    background: {Colors.TILE_BG_HOVER};
    border: 1px solid {Colors.BORDER_STRONG};
}}
QPushButton#IconButton {{
    background: transparent;
    border: 1px solid transparent;
    border-radius: 7px;
    color: {Colors.TEXT_SECONDARY};
}}
QPushButton#IconButton:hover {{
    background: {Colors.TILE_BG_HOVER};
    border: 1px solid {Colors.TILE_BORDER};
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton#Primary {{
    background: {Colors.ACCENT};
    border: 1px solid {Colors.ACCENT};
    border-radius: 7px;
    padding: 5px 14px;
    color: {Colors.ON_ACCENT};
    font-weight: 600;
}}
QPushButton#Primary:hover {{
    background: {Colors.ACCENT};
    border: 1px solid {Colors.ACCENT};
    color: {Colors.ON_ACCENT};
}}
QPushButton#Ghost {{
    background: transparent;
    border: 1px solid {Colors.BORDER};
    border-radius: 7px;
    padding: 5px 12px;
    color: {Colors.TEXT_SECONDARY};
}}
QPushButton#Ghost:hover {{
    background: {Colors.TILE_BG_HOVER};
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton#SettingsTab {{
    background: transparent;
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 5px 12px;
    color: {Colors.TEXT_SECONDARY};
    font-size: 11px;
    font-weight: 600;
}}
QPushButton#SettingsTab:hover {{
    background: {Colors.TILE_BG_HOVER};
    color: {Colors.TEXT_PRIMARY};
}}
QPushButton#SettingsTab[active="true"] {{
    background: {Colors.SURFACE_ALT};
    border: 1px solid {Colors.BORDER};
    color: {Colors.TEXT_PRIMARY};
}}
QScrollBar:vertical {{
    width: 6px;
    margin: 4px 2px 4px 0;
    background: transparent;
}}
QScrollBar::handle:vertical {{
    min-height: 30px;
    border-radius: 3px;
    background: {Colors.SCROLLBAR};
}}
QScrollBar::handle:vertical:hover {{
    background: {Colors.SCROLLBAR_HOVER};
}}
QScrollBar:horizontal {{
    height: 6px;
    margin: 2px 0 2px 4px;
    background: transparent;
}}
QScrollBar::handle:horizontal {{
    min-width: 30px;
    border-radius: 3px;
    background: {Colors.SCROLLBAR};
}}
QScrollBar::handle:horizontal:hover {{
    background: {Colors.SCROLLBAR_HOVER};
}}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical,
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal {{
    height: 0;
    width: 0;
    border: none;
}}
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical,
QScrollBar::add-page:horizontal, QScrollBar::sub-page:horizontal {{
    background: transparent;
}}
QLabel#TileTitle {{
    font-size: 12px;
    font-weight: 600;
    color: {Colors.TEXT_PRIMARY};
}}
QLabel#TileSubtitle {{
    font-size: 10.5px;
    color: {Colors.TEXT_SECONDARY};
}}
QMenu {{
    background: {Colors.MENU_BG};
    border: 1px solid {Colors.BORDER_STRONG};
    border-radius: 10px;
    padding: 4px;
}}
QMenu::item {{
    padding: 5px 12px;
    border-radius: 6px;
    font-size: 11px;
    color: {Colors.TEXT_PRIMARY};
}}
QMenu::item:selected {{
    background: {Colors.ACCENT_SOFT};
    color: {Colors.TEXT_PRIMARY};
}}
QMenu::separator {{
    height: 1px;
    background: {Colors.DIVIDER};
    margin: 4px 8px;
}}
QDialog {{
    background: {Colors.DIALOG_BG};
    border: 1px solid {Colors.DIALOG_BORDER};
    border-radius: 14px;
}}
QLabel#DialogTitle {{
    font-size: 16px;
    font-weight: 700;
    color: {Colors.TEXT_PRIMARY};
}}
QLabel#DialogSubtitle {{
    font-size: 10.5px;
    color: {Colors.TEXT_SECONDARY};
}}
QLabel#PageTitle {{
    font-size: 13px;
    font-weight: 700;
    color: {Colors.TEXT_PRIMARY};
}}
QLabel#PageSubtitle {{
    font-size: 10.5px;
    color: {Colors.TEXT_SECONDARY};
}}
QLabel#SettingLabel {{
    font-size: 11.5px;
    font-weight: 600;
    color: {Colors.TEXT_PRIMARY};
}}
QLabel#SettingDescription {{
    font-size: 10px;
    color: {Colors.TEXT_MUTED};
}}
QLabel#FooterHint {{
    font-size: 10px;
    color: {Colors.TEXT_MUTED};
}}
QLabel#MutedLabel {{
    font-size: 11px;
    color: {Colors.TEXT_MUTED};
}}
QLabel#LogoLetter {{
    font-size: 16px;
    font-weight: 800;
    color: {Colors.ACCENT};
}}
QFrame#LogoMark {{
    background: {Colors.ACCENT_SOFT};
    border: 1px solid {Colors.ACCENT_SOFT};
    border-radius: 10px;
}}
QFrame#Divider {{
    background: {Colors.DIVIDER};
    border: none;
    max-height: 1px;
    min-height: 1px;
}}
QFrame#Card {{
    background: {Colors.TILE_BG};
    border: 1px solid {Colors.TILE_BORDER};
    border-radius: 10px;
}}
QLineEdit {{
    background: {Colors.INPUT_BG};
    border: 1px solid {Colors.INPUT_BORDER};
    border-radius: 7px;
    padding: 5px 8px;
    color: {Colors.TEXT_PRIMARY};
    font-size: 11.5px;
    selection-background-color: {Colors.ACCENT_SOFT};
}}
QLineEdit:focus {{
    border: 1px solid {Colors.ACCENT};
    background: {Colors.INPUT_BG_FOCUS};
}}
QLineEdit:disabled {{
    color: {Colors.TEXT_MUTED};
}}
QComboBox {{
    background: {Colors.INPUT_BG};
    border: 1px solid {Colors.INPUT_BORDER};
    border-radius: 6px;
    padding: 3px 6px;
    font-size: 10.5px;
    min-height: 22px;
    color: {Colors.TEXT_PRIMARY};
}}
QComboBox:hover {{
    border: 1px solid {Colors.BORDER_STRONG};
}}
QComboBox:focus {{
    border: 1px solid {Colors.ACCENT};
    background: {Colors.INPUT_BG_FOCUS};
}}
QComboBox::drop-down {{
    border: none;
    width: 18px;
}}
QComboBox QAbstractItemView {{
    background: {Colors.MENU_BG};
    border: 1px solid {Colors.BORDER_STRONG};
    border-radius: 8px;
    outline: none;
    selection-background-color: {Colors.ACCENT_SOFT};
    selection-color: {Colors.TEXT_PRIMARY};
}}
QSpinBox, QDoubleSpinBox {{
    background: {Colors.INPUT_BG};
    border: 1px solid {Colors.INPUT_BORDER};
    border-radius: 6px;
    padding: 3px 6px;
    font-size: 10.5px;
    min-height: 22px;
    color: {Colors.TEXT_PRIMARY};
}}
QSpinBox:focus, QDoubleSpinBox:focus {{
    border: 1px solid {Colors.ACCENT};
    background: {Colors.INPUT_BG_FOCUS};
}}
QSpinBox::up-button, QDoubleSpinBox::up-button,
QSpinBox::down-button, QDoubleSpinBox::down-button {{
    width: 16px;
    background: transparent;
    border: none;
}}
QSpinBox::down-button, QDoubleSpinBox::down-button {{
    subcontrol-origin: border;
    subcontrol-position: center right;
}}
QSlider::groove:horizontal {{
    height: 4px;
    background: {Colors.BORDER};
    border-radius: 2px;
}}
QSlider::sub-page:horizontal {{
    background: {Colors.ACCENT};
    border-radius: 2px;
}}
QSlider::handle:horizontal {{
    background: {Colors.SURFACE};
    border: 1px solid {Colors.BORDER_STRONG};
    width: 12px;
    height: 12px;
    margin: -5px 0;
    border-radius: 7px;
}}
QSlider::handle:horizontal:hover {{
    background: {Colors.ACCENT};
    border: 1px solid {Colors.ACCENT};
}}
QListWidget#PluginList {{
    background: transparent;
    border: none;
    outline: none;
}}
QListWidget#PluginList::item {{
    padding: 7px 9px;
    border-radius: 7px;
    font-size: 11px;
    color: {Colors.TEXT_SECONDARY};
}}
QListWidget#PluginList::item:hover {{
    background: {Colors.TILE_BG_HOVER};
    color: {Colors.TEXT_PRIMARY};
}}
QListWidget#PluginList::item:selected {{
    background: {Colors.ACCENT_SOFT};
    color: {Colors.TEXT_PRIMARY};
}}
QScrollArea#SettingsScroll,
QScrollArea#TileScroll {{
    background: transparent;
    border: none;
}}
QWidget#SettingsContent,
QWidget#TilesHost {{
    background: transparent;
}}
QToolTip {{
    background: {Colors.MENU_BG};
    color: {Colors.TEXT_PRIMARY};
    border: 1px solid {Colors.BORDER_STRONG};
    border-radius: 6px;
    padding: 4px 8px;
}}
"""
    _STYLESHEET_CACHE[key] = stylesheet
    return stylesheet


_apply_theme_colors_original = apply_theme_colors


def apply_theme_colors(
    theme_preference: str = "dark",
    accent_preference: str = "blue",
) -> tuple[Theme, str]:
    _clear_stylesheet_cache()
    return _apply_theme_colors_original(theme_preference, accent_preference)


STYLESHEET = build_stylesheet()
