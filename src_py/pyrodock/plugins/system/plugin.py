from __future__ import annotations

import math
from collections import deque

from PySide6.QtCore import QSize, Slot
from PySide6.QtWidgets import QHBoxLayout, QLabel, QMenu, QVBoxLayout, QWidget

from ...core.plugin import Plugin, PluginContext, SettingField
from ...core.sampler import PeriodicSampler
from ...ui.chart import HISTORY_LENGTH, SAMPLE_INTERVAL_SECONDS, HistoryChart
from ...ui.icons import get_icon
from ...ui.theme import Colors
from ...ui.widgets import Tile
from .monitor import SystemMonitor

_FIGURE_SPACE = "\u2007"


def _format_rate(bps: float) -> str:
    if bps < 1024:
        return f"{bps:.0f} B/s"
    kbps = bps / 1024.0
    if kbps < 1024:
        return f"{kbps:.0f} KB/s"
    mbps = kbps / 1024.0
    return f"{mbps:.1f} MB/s"


def _nice_network_scale(peak_bps: float) -> float:
    value = max(peak_bps, 1024.0)
    base = 10.0 ** math.floor(math.log10(value))
    fraction = value / base
    if fraction <= 1.0:
        step = 1.0
    elif fraction <= 2.0:
        step = 2.0
    elif fraction <= 5.0:
        step = 5.0
    else:
        step = 10.0
    return step * base


class NetworkRates(QWidget):
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.setAccessibleName("Network download and upload rates")
        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(12)
        self._down_label = self._add_rate(layout, "download", "Download")
        self._up_label = self._add_rate(layout, "upload", "Upload")

    def _add_rate(self, layout: QHBoxLayout, icon: str, label: str) -> QLabel:
        group = QWidget(self)
        group_layout = QHBoxLayout(group)
        group_layout.setContentsMargins(0, 0, 0, 0)
        group_layout.setSpacing(4)
        icon_label = QLabel(group)
        icon_label.setPixmap(
            get_icon(icon, Colors.SUCCESS if icon == "download" else Colors.ACCENT, 13)
            .pixmap(13, 13)
        )
        icon_label.setFixedSize(13, 13)
        icon_label.setAccessibleName(label)
        rate_label = QLabel("0 B/s", group)
        rate_label.setObjectName("TileSubtitle")
        rate_label.setToolTip(f"{label} rate")
        group_layout.addWidget(icon_label)
        group_layout.addWidget(rate_label)
        layout.addWidget(group)
        return rate_label

    def set_rates(self, down_bps: float | None, up_bps: float | None) -> None:
        self._down_label.setText("--" if down_bps is None else _format_rate(down_bps))
        self._up_label.setText("--" if up_bps is None else _format_rate(up_bps))


class SystemHistory(QWidget):
    def __init__(
        self,
        parent: QWidget | None = None,
        *,
        sample_interval: float = SAMPLE_INTERVAL_SECONDS,
    ):
        super().__init__(parent)
        self.setFixedHeight(138)
        self.setAccessibleName("CPU, RAM, and network usage history")
        self.setToolTip("CPU, RAM, and network usage over approximately one minute")
        self._sample_interval = sample_interval
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(2)
        self._usage_chart = HistoryChart(
            [("CPU", Colors.ACCENT), ("RAM", Colors.WARNING)],
            "0–100%",
            history_len=HISTORY_LENGTH,
            sample_interval=sample_interval,
            parent=self,
        )
        self._network_chart = HistoryChart(
            [("DOWN", Colors.SUCCESS), ("UP", Colors.ACCENT)],
            f"max {_format_rate(1024)}",
            history_len=HISTORY_LENGTH,
            sample_interval=sample_interval,
            parent=self,
        )
        layout.addWidget(self._usage_chart)
        layout.addWidget(self._network_chart)

    def sizeHint(self) -> QSize:
        return QSize(200, 138)

    def set_sample_interval(self, interval: float) -> None:
        self._sample_interval = interval
        self._usage_chart.set_sample_interval(interval)
        self._network_chart.set_sample_interval(interval)

    def retheme(self) -> None:
        self._usage_chart.set_series_colors([Colors.ACCENT, Colors.WARNING])
        self._network_chart.set_series_colors([Colors.SUCCESS, Colors.ACCENT])

    def set_samples(
        self, samples: list[tuple[float, int, float, float, float]]
    ) -> None:
        if not samples:
            return
        self._usage_chart.set_samples(
            [
                [(sample[0], float(sample[1])) for sample in samples],
                [(sample[0], sample[2]) for sample in samples],
            ]
        )

        peak_bps = max(max(sample[3], sample[4]) for sample in samples)
        scale = _nice_network_scale(peak_bps)
        self._network_chart.set_scale_label(f"max {_format_rate(scale)}")
        self._network_chart.set_samples(
            [
                [(sample[0], sample[3] * 100.0 / scale) for sample in samples],
                [(sample[0], sample[4] * 100.0 / scale) for sample in samples],
            ]
        )


class SystemPlugin(Plugin):
    id = "system"
    name = "System"
    icon = "activity"
    priority = 15

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._monitor: SystemMonitor | None = None
        self._last_snap: dict | None = None
        self._history: deque[tuple[float, int, float, float, float]] = deque(
            maxlen=HISTORY_LENGTH + 1
        )
        self._chart: SystemHistory | None = None
        self._network_rates: NetworkRates | None = None
        self._interval = float(
            ctx.config.get("sample_interval_seconds", default=SAMPLE_INTERVAL_SECONDS)
        )
        self._sampler = PeriodicSampler(
            self._sample,
            self._interval,
            "system-monitor",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "sample_interval_seconds",
                "Sample interval",
                "float",
                "How often system metrics are sampled.",
                minimum=0.25,
                maximum=5.0,
                step=0.25,
                default=SAMPLE_INTERVAL_SECONDS,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        interval = float(values.get("sample_interval_seconds", self._interval))
        if interval != self._interval:
            self._set_interval(interval)

    def retheme(self) -> None:
        if self._chart is not None:
            self._chart.retheme()

    def _set_interval(self, interval: float) -> None:
        self._interval = interval
        self._sampler.stop()
        self._sampler = PeriodicSampler(
            self._sample,
            interval,
            "system-monitor",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()
        if self._chart is not None:
            self._chart.set_sample_interval(interval)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("System").subtitle("Loading...")
        tile.action("refresh", "Refresh now", self._refresh)
        self._network_rates = NetworkRates()
        tile.set_subtitle_widget(self._network_rates)
        self._chart = SystemHistory(sample_interval=self._interval)
        tile.add_detail_widget(self._chart)
        self._tile = tile
        if self._history:
            self._chart.set_samples(list(self._history))
        if self._last_snap is not None:
            self._update_tile(self._last_snap)
        self._refresh()
        return tile

    def header_text(self) -> tuple[str, str]:
        snap = self._last_snap
        if snap is None:
            return ("CPU -", "muted")
        pct = snap["cpu_percent"]
        pct_text = str(pct).rjust(3, _FIGURE_SPACE)
        ram_used = f"{snap['ram_used_gb']:.1f}".rjust(5, _FIGURE_SPACE)
        ram_total = f"{snap['ram_total_gb']:.0f}".rjust(4, _FIGURE_SPACE)
        color = "success" if pct < 40 else "warning" if pct < 75 else "danger"
        return (f"CPU {pct_text}% · RAM {ram_used}/{ram_total}G", color)

    def header_network_rates(self) -> tuple[str, str] | None:
        if self._last_snap is None:
            return None
        return (
            _format_rate(self._last_snap["net_down_bps"]),
            _format_rate(self._last_snap["net_up_bps"]),
        )

    def menu(self) -> QMenu | None:
        m = QMenu()
        m.addAction("Refresh now", self._refresh)
        return m

    def dispose(self) -> None:
        self._sampler.stop()

    def _refresh(self) -> None:
        self._sampler.request()

    def _sample(self) -> dict | None:
        if self._monitor is None:
            self._monitor = SystemMonitor()
        return self._monitor.snapshot()

    @Slot(object, float)
    def _apply_sample(self, snap: object, sampled_at: float) -> None:
        if snap is None:
            self._last_snap = None
            if self._tile is not None:
                self._tile.title("System unavailable")
                if self._network_rates is not None:
                    self._network_rates.set_rates(None, None)
                self._tile.set_status("muted")
            self.header_changed.emit()
            return

        if not isinstance(snap, dict):
            raise TypeError("System monitor returned an invalid snapshot")
        self._last_snap = snap
        cpu_percent = int(snap["cpu_percent"])
        ram_percent = float(snap["ram_percent"])
        down_bps = float(snap["net_down_bps"])
        up_bps = float(snap["net_up_bps"])
        self._history.append(
            (sampled_at, cpu_percent, ram_percent, down_bps, up_bps)
        )
        if self._chart is not None:
            self._chart.set_samples(list(self._history))

        self._update_tile(snap)
        self.header_changed.emit()

    def _update_tile(self, snap: dict) -> None:
        if self._tile is None:
            return
        cpu_percent = snap["cpu_percent"]
        ram_used = snap["ram_used_gb"]
        ram_total = snap["ram_total_gb"]
        down_bps = snap["net_down_bps"]
        up_bps = snap["net_up_bps"]
        self._tile.title(f"CPU {cpu_percent}% · RAM {ram_used:.1f}/{ram_total:.0f}G")
        if self._network_rates is not None:
            self._network_rates.set_rates(down_bps, up_bps)
        status = (
            "success" if cpu_percent < 40
            else "warning" if cpu_percent < 75
            else "danger"
        )
        self._tile.set_status(status)
