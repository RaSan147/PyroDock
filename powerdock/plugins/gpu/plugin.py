from __future__ import annotations

from collections import deque

from PySide6.QtCore import QPointF, QRect, QSize, Qt, QTimer
from PySide6.QtGui import QColor, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import QMenu, QWidget

from ...core.plugin import Plugin, PluginContext
from ...ui.theme import Colors
from ...ui.widgets import Tile
from .monitor import GpuMonitor

_FIGURE_SPACE = "\u2007"


class GpuHistory(QWidget):
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self._gpu: list[int] = []
        self._vram: list[float] = []
        self.setFixedHeight(56)
        self.setAccessibleName("GPU and VRAM usage history")
        self.setToolTip("GPU utilization and VRAM usage over approximately one minute")

    def sizeHint(self) -> QSize:
        return QSize(200, 56)

    def set_samples(self, gpu: list[int], vram: list[float]) -> None:
        self._gpu = gpu
        self._vram = vram
        self.update()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        plot = self.rect().adjusted(2, 14, -3, -3)

        painter.setPen(QColor(Colors.ACCENT))
        painter.drawText(2, 11, "GPU")
        painter.setPen(QColor(Colors.WARNING))
        painter.drawText(38, 11, "VRAM")

        painter.setPen(QPen(QColor(255, 255, 255, 28), 1))
        for level in (0.33, 0.66):
            y = plot.bottom() - plot.height() * level
            painter.drawLine(QPointF(plot.left(), y), QPointF(plot.right(), y))

        self._draw_series(painter, plot, self._gpu, Colors.ACCENT)
        self._draw_series(painter, plot, self._vram, Colors.WARNING)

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


class GpuPlugin(Plugin):
    id = "gpu"
    name = "GPU"
    icon = "gpu"
    priority = 10

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._monitor = GpuMonitor()
        self._last_snap: dict | None = None
        self._mode = ctx.config.get("mode", default="merged")
        self._history: deque[tuple[int, float]] = deque(maxlen=30)
        self._chart: GpuHistory | None = None
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._refresh)
        self._timer.start(2000)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("GPU").subtitle("Loading...")
        tile.action("refresh", "Cycle display mode", self._cycle_mode)
        self._chart = GpuHistory()
        tile.add_detail_widget(self._chart)
        self._tile = tile
        self._refresh()
        return tile

    def header_text(self) -> tuple[str, str]:
        snap = self._last_snap
        if snap is None:
            return ("GPU -", "muted")
        pct = snap["gpu_percent"]
        vram_used = snap["vram_used_mb"] / 1024.0
        vram_total = snap["vram_total_mb"] / 1024.0
        pct_text = str(pct).rjust(3, _FIGURE_SPACE)
        vram_used_text = f"{vram_used:.1f}".rjust(5, _FIGURE_SPACE)
        vram_total_text = f"{vram_total:.0f}".rjust(4, _FIGURE_SPACE)
        color = "success" if pct < 40 else "warning" if pct < 75 else "danger"
        return (f"GPU {pct_text}% · {vram_used_text}/{vram_total_text}G", color)

    def header_gpu_temperature(self) -> str | None:
        temperature = (
            None if self._last_snap is None else self._last_snap["temperature_c"]
        )
        return None if temperature is None else f"GPU {temperature}°C"

    def primary_action(self) -> None:
        self._cycle_mode()

    def menu(self) -> QMenu | None:
        m = QMenu()
        m.addAction("Cycle display mode", self._cycle_mode)
        m.addAction("Refresh now", self._refresh)
        return m

    def dispose(self) -> None:
        self._timer.stop()

    def _refresh(self) -> None:
        if self._tile is None:
            return
        if not self._monitor.available:
            self._last_snap = None
            self._tile.title("No NVIDIA GPU").subtitle("NVML unavailable")
            self._tile.set_status("muted")
            self.header_changed.emit()
            return

        snaps = self._monitor.snapshot()
        if not snaps:
            self._last_snap = None
            self._tile.title("No devices").subtitle("")
            self._tile.set_status("muted")
            self.header_changed.emit()
            return

        self._last_snap = self._monitor.merged(snaps)
        if self._mode == "merged":
            used_mb = sum(s["vram_used_mb"] for s in snaps)
            total_mb = sum(s["vram_total_mb"] for s in snaps)
            gpu_percent = sum(s["gpu_percent"] for s in snaps) // len(snaps)
            label = f"{len(snaps)} GPUs"
        else:
            idx = (
                self._mode
                if isinstance(self._mode, int) and self._mode < len(snaps)
                else 0
            )
            snap = snaps[idx]
            used_mb = snap["vram_used_mb"]
            total_mb = snap["vram_total_mb"]
            gpu_percent = snap["gpu_percent"]
            label = snap["name"]

        self._tile.title(f"{label} · GPU {gpu_percent}%")
        self._tile.subtitle(
            f"VRAM {used_mb / 1024:.1f}/{total_mb / 1024:.1f} GB"
        )
        vram_percent = used_mb * 100 / total_mb if total_mb else 0.0
        self._history.append((gpu_percent, vram_percent))
        if self._chart is not None:
            self._chart.set_samples(
                [sample[0] for sample in self._history],
                [sample[1] for sample in self._history],
            )
        status = (
            "success" if gpu_percent < 40
            else "warning" if gpu_percent < 75
            else "danger"
        )
        self._tile.set_status(status)
        self.header_changed.emit()

    def _cycle_mode(self) -> None:
        if not self._monitor.available:
            return
        snaps = self._monitor.snapshot()
        if not snaps:
            return
        modes: list = ["merged", *range(len(snaps))]
        try:
            i = modes.index(self._mode)
        except ValueError:
            i = 0
        self._mode = modes[(i + 1) % len(modes)]
        self.ctx.config.set("mode", self._mode)
        self._refresh()
