from __future__ import annotations

from abc import ABCMeta, abstractmethod
from dataclasses import dataclass
from typing import Callable, ClassVar

from PySide6.QtCore import QObject, Signal
from PySide6.QtWidgets import QMenu

from ..config import ScopedConfig
from ..ui.widgets import Tile


class PluginMeta(ABCMeta, type(QObject)):
    pass


@dataclass
class SettingField:
    key: str
    label: str
    kind: str = "text"
    description: str = ""
    choices: tuple[tuple[str, str], ...] = ()
    minimum: float = 0.0
    maximum: float = 100.0
    step: float = 1.0
    integer: bool = True
    default: object = None
    placeholder: str = ""


@dataclass
class PluginContext:
    """Services the shell hands to each plugin."""

    config: ScopedConfig
    window: QObject


class Plugin(QObject, metaclass=PluginMeta):
    id: ClassVar[str]
    name: ClassVar[str]
    icon: ClassVar[str] = ""
    priority: ClassVar[int] = 100

    header_changed = Signal()

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx.window)
        self.ctx = ctx
        self._tile: Tile | None = None

    @abstractmethod
    def create_tile(self) -> Tile:
        """Build the plugin's tile. Called once by the shell."""

    def settings_fields(self) -> tuple[SettingField, ...]:
        """Return the settings this plugin exposes in the Settings page."""
        return ()

    def apply_settings(self, values: dict[str, object]) -> None:
        """Persist and apply a mapping of setting key to value."""
        for key, value in values.items():
            self.ctx.config.set(key, value)

    def retheme(self) -> None:
        """Refresh colors captured when the plugin built its widgets."""

    def header_text(self) -> tuple[str, str]:
        """Return (short label, status color key). Empty label hides the pill."""
        return ("", "muted")

    def header_subtext(self) -> str:
        """Return optional secondary header text."""
        return ""

    def header_subtext_value(self) -> str:
        """Return the raw value copied from the secondary header text."""
        return self.header_subtext()

    def header_currency(self) -> str:
        """Return optional converted currency text for the secondary header."""
        return ""

    def header_currency_value(self) -> str:
        """Return the raw converted value copied from the secondary header."""
        return ""

    def header_network_rates(self) -> tuple[str, str] | None:
        """Return optional formatted download and upload rates."""
        return None

    def header_gpu_temperature(self) -> str | None:
        """Return an optional temperature for the secondary header line."""
        return None

    def header_controls(self) -> list[tuple[str, str, Callable, str]]:
        """Tiny buttons inside the pill: (icon, tooltip, callback, color)."""
        return []

    def header_subtext_control(self) -> tuple[str, str, Callable] | None:
        """Optional tiny button after the subtext: (icon, tooltip, callback)."""
        return None

    def on_pill_context(self) -> bool:
        """Hook run when the pill is right-clicked, before the menu opens.

        Return True to consume the click (no menu is shown). Pill menus only
        ever contain the plugin's own entries, never global ones.
        """
        return False

    def primary_action(self) -> None:
        """Called when the header pill is left-clicked."""

    def menu(self) -> QMenu | None:
        """Return a QMenu for right-click. Optional."""
        return None

    def dispose(self) -> None:
        """Tear down timers / sockets. Called on shutdown."""
