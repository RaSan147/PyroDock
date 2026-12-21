from __future__ import annotations

import time
from collections import deque

import psutil

from ...core.plugin import Plugin, PluginContext, SettingField
from ...core.sampler import PeriodicSampler
from ...ui.chart import HistoryChart
from ...ui.theme import Colors
from ...ui.widgets import Tile

_SAMPLE_INTERVAL = 60.0
_HISTORY_LEN = 120
_LOW_BATTERY_THRESHOLD = 15


def _format_remaining(seconds: float | None) -> str:
    if seconds is None or seconds < 0:
        return "--"
    total = int(seconds)
    hours, rem = divmod(total, 3600)
    minutes, _ = divmod(rem, 60)
    if hours:
        return f"{hours}h {minutes}m"
    return f"{minutes}m"


class BatteryPlugin(Plugin):
    id = "battery"
    name = "Battery"
    icon = "battery"
    priority = 5

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._history: deque[tuple[float, float]] = deque(maxlen=_HISTORY_LEN)
        self._chart: HistoryChart | None = None
        self._tile: Tile | None = None
        self._interval = float(
            ctx.config.get("sample_interval_seconds", default=_SAMPLE_INTERVAL)
        )
        self._low_threshold = int(
            ctx.config.get("low_battery_threshold", default=_LOW_BATTERY_THRESHOLD)
        )
        self._sampler = PeriodicSampler(
            self._sample,
            self._interval,
            "battery-poll",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("Battery").subtitle("Reading...")
        tile.action("refresh", "Refresh battery status", self._refresh)
        self._chart = HistoryChart(
            [("Battery", Colors.ACCENT)],
            "%",
            history_len=_HISTORY_LEN,
            sample_interval=_SAMPLE_INTERVAL,
            parent=None,
        )
        tile.add_detail_widget(self._chart)
        self._tile = tile
        self._refresh()
        return tile

    def header_text(self) -> tuple[str, str]:
        if not self._history:
            return ("Battery", "muted")
        percent = self._history[-1][1]
        color = (
            "danger"
            if percent <= 15
            else "warning" if percent <= 30 else "success"
        )
        return (f"Batt {percent:.0f}%", color)

    def menu(self):
        from PySide6.QtWidgets import QMenu

        m = QMenu()
        m.addAction("Refresh now", self._refresh)
        return m

    def dispose(self) -> None:
        self._sampler.stop()

    def _refresh(self) -> None:
        self._sampler.request()

    def _sample(self):
        try:
            batt = psutil.sensors_battery()
        except (OSError, RuntimeError, AttributeError, NotImplementedError):
            return None
        if batt is None:
            return None
        return {
            "percent": float(batt.percent),
            "plugged": bool(batt.power_plugged),
            "secs_left": (
                None
                if batt.secs_left is None or batt.secs_left == psutil.POWER_TIME_UNKNOWN
                else float(batt.secs_left)
            ),
        }

    def _apply_sample(self, snap: object, sampled_at: float) -> None:
        if snap is None or not isinstance(snap, dict):
            self._set_unavailable()
            return
        percent = float(snap["percent"])
        plugged = bool(snap["plugged"])
        secs_left = snap.get("secs_left")
        self._history.append((time.monotonic(), percent))
        if self._chart is not None:
            self._chart.set_samples([list(self._history)])
        self._update_tile(percent, plugged, secs_left)
        self.header_changed.emit()

    def _set_unavailable(self) -> None:
        if self._tile is None:
            return
        self._tile.title("Battery").subtitle("No battery detected")
        self._tile.set_status("muted")
        self.header_changed.emit()

    def _update_tile(self, percent: float, plugged: bool, secs_left: float | None) -> None:
        if self._tile is None:
            return
        if plugged:
            if percent >= 100:
                subtitle = f"Full · {percent:.0f}% · plugged in"
            else:
                left = _format_remaining(secs_left) if secs_left is not None else "--"
                subtitle = f"Charging · {percent:.0f}% · {left} left"
        else:
            left = _format_remaining(secs_left) if secs_left is not None else "--"
            subtitle = f"Discharging · {percent:.0f}% · {left} left"
        self._tile.title(f"Battery · {percent:.0f}%")
        self._tile.subtitle(subtitle)
        color = (
            "danger"
            if percent <= self._low_threshold and not plugged
            else "warning" if percent <= 30 and not plugged else "success"
        )
        self._tile.set_status(color)

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "sample_interval_seconds",
                "Sample interval",
                "float",
                "How often battery status is sampled.",
                minimum=5.0,
                maximum=300.0,
                step=5.0,
                default=_SAMPLE_INTERVAL,
            ),
            SettingField(
                "low_battery_threshold",
                "Low battery threshold",
                "int",
                "Percent at which the battery pill shows a warning.",
                minimum=5,
                maximum=50,
                step=1,
                default=_LOW_BATTERY_THRESHOLD,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        interval = float(
            values.get("sample_interval_seconds", self._interval)
        )
        if interval != self._interval:
            self._set_interval(interval)
        threshold = int(
            values.get("low_battery_threshold", self._low_threshold)
        )
        if threshold != self._low_threshold:
            self._low_threshold = threshold
            self.header_changed.emit()

    def _set_interval(self, interval: float) -> None:
        self._interval = interval
        self._sampler.stop()
        self._sampler = PeriodicSampler(
            self._sample,
            interval,
            "battery-poll",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()
