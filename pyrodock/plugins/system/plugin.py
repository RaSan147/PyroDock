from __future__ import annotations

from collections import deque

from PySide6.QtCore import QPointF, QRect, QSize, Qt, QTimer
from PySide6.QtGui import QColor, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import QHBoxLayout, QLabel, QMenu, QWidget

from ...core.plugin import Plugin, PluginContext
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
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self._cpu: list[int] = []
        self._ram: list[float] = []
        self._net: list[float] = []
        self.setFixedHeight(56)
        self.setAccessibleName("CPU, RAM, and network usage history")
        self.setToolTip("CPU, RAM, and network usage over approximately one minute")

    def sizeHint(self) -> QSize:
        return QSize(200, 56)

    def set_samples(
        self, cpu: list[int], ram: list[float], net: list[float]
    ) -> None:
        self._cpu = cpu
        self._ram = ram
        self._net = net
        self.update()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        plot = self.rect().adjusted(2, 14, -3, -3)

        painter.setPen(QColor(Colors.ACCENT))
        painter.drawText(2, 11, "CPU")
        painter.setPen(QColor(Colors.WARNING))
        painter.drawText(36, 11, "RAM")
        painter.setPen(QColor(Colors.SUCCESS))
        painter.drawText(72, 11, "NET")

        painter.setPen(QPen(QColor(255, 255, 255, 28), 1))
        for level in (0.33, 0.66):
            y = plot.bottom() - plot.height() * level
            painter.drawLine(QPointF(plot.left(), y), QPointF(plot.right(), y))

        self._draw_series(painter, plot, self._cpu, Colors.ACCENT)
        self._draw_series(painter, plot, self._ram, Colors.WARNING)
        self._draw_series(painter, plot, self._net, Colors.SUCCESS)

    @staticmethod
    def _draw_series(
        painter: QPainter,
        plot: QRect,
        values: list[int] | list[float],
        color: str,
    ) -> None:
        if not values:
            return
        max_pts = 60
        n = len(values)
        start_idx = max(0, max_pts - n)
        path = QPainterPath()
        pts: list[QPointF] = []
        for index, value in enumerate(values):
            x = plot.left() + plot.width() * (start_idx + index) / max(1, max_pts - 1)
            y = plot.bottom() - plot.height() * max(0.0, min(100.0, float(value))) / 100.0
            pt = QPointF(x, y)
            pts.append(pt)
            if index == 0:
                path.moveTo(pt)
            else:
                path.lineTo(pt)
        if len(pts) == 1:
            painter.setPen(Qt.PenStyle.NoPen)
            painter.setBrush(QColor(color))
            painter.drawEllipse(pts[0], 2.5, 2.5)
            return
        painter.setPen(QPen(QColor(color), 1.8))
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.drawPath(path)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(color))
        painter.drawEllipse(pts[-1], 2.5, 2.5)


class SystemPlugin(Plugin):
    id = "system"
    name = "System"
    icon = "activity"
    priority = 15

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._monitor = SystemMonitor()
        self._last_snap: dict | None = None
        self._history: deque[tuple[int, float, float]] = deque(maxlen=30)
        self._chart: SystemHistory | None = None
        self._network_rates: NetworkRates | None = None
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._refresh)
        self._timer.start(2000)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("System").subtitle("Loading...")
        tile.action("refresh", "Refresh now", self._refresh)
        self._network_rates = NetworkRates()
        tile.set_subtitle_widget(self._network_rates)
        self._chart = SystemHistory()
        tile.add_detail_widget(self._chart)
        self._tile = tile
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
        self._timer.stop()

    def _refresh(self) -> None:
        if self._tile is None:
            return
        snap = self._monitor.snapshot()
        self._last_snap = snap
        if snap is None:
            self._tile.title("System unavailable")
            if self._network_rates is not None:
                self._network_rates.set_rates(None, None)
            self._tile.set_status("muted")
            self.header_changed.emit()
            return

        cpu_percent = snap["cpu_percent"]
        ram_used = snap["ram_used_gb"]
        ram_total = snap["ram_total_gb"]
        ram_percent = snap["ram_percent"]
        down_bps = snap["net_down_bps"]
        up_bps = snap["net_up_bps"]

        self._tile.title(f"CPU {cpu_percent}% · RAM {ram_used:.1f}/{ram_total:.0f}G")
        if self._network_rates is not None:
            self._network_rates.set_rates(down_bps, up_bps)

        total_bps = down_bps + up_bps
        self._history.append((cpu_percent, ram_percent, total_bps))
        if self._chart is not None:
            peak_bps = max([s[2] for s in self._history] + [1024 * 100])
            self._chart.set_samples(
                [s[0] for s in self._history],
                [s[1] for s in self._history],
                [s[2] * 100.0 / peak_bps for s in self._history],
            )

        status = (
            "success" if cpu_percent < 40
            else "warning" if cpu_percent < 75
            else "danger"
        )
        self._tile.set_status(status)
        self.header_changed.emit()
