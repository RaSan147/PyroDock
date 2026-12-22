from __future__ import annotations

import math
import time
from collections.abc import Sequence
from dataclasses import dataclass

from PySide6.QtCore import QPointF, QRectF, QSize, Qt, QTimer
from PySide6.QtGui import QColor, QFont, QLinearGradient, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import QWidget

from .theme import Colors

Sample = tuple[float, float]
HISTORY_LENGTH = 120
SAMPLE_INTERVAL_SECONDS = 0.5


@dataclass(frozen=True)
class GraphSeries:
    label: str
    color: str
    samples: tuple[Sample, ...] = ()


def interpolate_delayed_value(
    samples: Sequence[Sample], display_time: float
) -> float | None:
    previous: Sample | None = None
    following: Sample | None = None
    for sample in samples:
        if sample[0] > display_time:
            following = sample
            break
        previous = sample

    if previous is None:
        return samples[0][1] if samples else None
    if following is None:
        return previous[1]

    duration = max(0.001, following[0] - previous[0])
    progress = max(0.0, min(1.0, (display_time - previous[0]) / duration))
    eased = progress * progress * (3.0 - 2.0 * progress)
    return previous[1] + (following[1] - previous[1]) * eased


class HistoryChart(QWidget):
    def __init__(
        self,
        series: Sequence[tuple[str, str]],
        scale_label: str,
        *,
        history_len: int = HISTORY_LENGTH,
        sample_interval: float = SAMPLE_INTERVAL_SECONDS,
        parent: QWidget | None = None,
    ):
        super().__init__(parent)
        if not series:
            raise ValueError("A history chart needs at least one series")
        if history_len < 2:
            raise ValueError("History length must be at least two samples")
        if not math.isfinite(sample_interval) or sample_interval <= 0:
            raise ValueError("Sample interval must be a positive finite number")

        self._series = tuple(GraphSeries(label, color) for label, color in series)
        self._scale_label = scale_label
        self._history_len = history_len
        self._sample_interval = sample_interval
        self.setFixedHeight(68)
        self.setAccessibleName("Usage history chart")
        self.setMouseTracking(True)
        self._mono_ref = 0.0
        self._wall_ref = 0.0
        self._hover_x: float | None = None
        self._hover_series: GraphSeries | None = None
        self._hover_value = 0.0
        self._hover_wall = 0.0
        self._show_fills = True

        self._animation_timer = QTimer(self)
        self._animation_timer.timeout.connect(self.update)
        self._animation_timer.start(33)

    def sizeHint(self) -> QSize:
        return QSize(200, 68)

    def set_samples(self, samples: Sequence[Sequence[Sample]]) -> None:
        if len(samples) != len(self._series):
            raise ValueError(
                f"Expected {len(self._series)} series, received {len(samples)}"
            )

        updated: list[GraphSeries] = []
        for definition, values in zip(self._series, samples):
            points: list[Sample] = []
            previous_time: float | None = None
            for timestamp, value in values:
                timestamp = float(timestamp)
                value = float(value)
                if not math.isfinite(timestamp) or not math.isfinite(value):
                    raise ValueError("Graph samples must be finite numbers")
                if previous_time is not None and timestamp < previous_time:
                    raise ValueError("Graph samples must be ordered by timestamp")
                points.append((timestamp, value))
                previous_time = timestamp
            updated.append(
                GraphSeries(definition.label, definition.color, tuple(points))
            )
        self._series = tuple(updated)
        if updated and updated[0].samples:
            self._mono_ref = float(updated[0].samples[-1][0])
            self._wall_ref = time.time()
        self.update()

    def set_scale_label(self, label: str) -> None:
        if label == self._scale_label:
            return
        self._scale_label = label
        self.update()

    def set_sample_interval(self, interval: float) -> None:
        if not math.isfinite(interval) or interval <= 0:
            raise ValueError("Sample interval must be a positive finite number")
        self._sample_interval = float(interval)
        self.update()

    def set_series_colors(self, colors: Sequence[str]) -> None:
        if len(colors) != len(self._series):
            raise ValueError("Expected one color per series")
        self._series = tuple(
            GraphSeries(series.label, str(color), series.samples)
            for series, color in zip(self._series, colors)
        )
        self.update()

    def set_show_fills(self, show: bool) -> None:
        self._show_fills = bool(show)
        self.update()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        plot = QRectF(self.rect()).adjusted(2, 14, -3, -2)

        font_metrics = painter.fontMetrics()
        legend_x = 2
        painter.setPen(QColor(Colors.TEXT_SECONDARY))
        for series in self._series:
            painter.drawText(legend_x, 11, series.label)
            legend_x += font_metrics.horizontalAdvance(series.label) + 12

        painter.drawText(
            self.width() - 3 - font_metrics.horizontalAdvance(self._scale_label),
            11,
            self._scale_label,
        )

        painter.setPen(QPen(QColor(Colors.GRID), 1))
        for fraction in (0.0, 0.25, 0.5, 0.75, 1.0):
            y = plot.bottom() - plot.height() * fraction
            painter.drawLine(QPointF(plot.left(), y), QPointF(plot.right(), y))

        now = time.monotonic()
        display_time = now - self._sample_interval
        for series in self._series:
            self._draw_series(
                painter,
                plot,
                series,
                display_time,
                self._history_len,
                self._sample_interval,
            )

        if self._hover_x is not None and self._hover_series is not None:
            self._draw_hover(
                painter,
                plot,
                display_time,
                font_metrics,
            )

    def _draw_series(
        self,
        painter: QPainter,
        plot: QRectF,
        series: GraphSeries,
        display_time: float,
        history_len: int,
        sample_interval: float,
    ) -> None:
        if not series.samples:
            return

        span = (history_len - 1) * sample_interval
        start_time = display_time - span
        points: list[QPointF] = []
        width = plot.width()
        for timestamp, value in series.samples:
            if timestamp > display_time:
                break
            if timestamp < start_time:
                continue
            ratio = (timestamp - start_time) / span
            points.append(
                QPointF(
                    plot.left() + width * ratio,
                    plot.bottom()
                    - plot.height() * max(0.0, min(100.0, value)) / 100.0,
                )
            )

        endpoint_value = interpolate_delayed_value(series.samples, display_time)
        if endpoint_value is None:
            return
        endpoint = QPointF(
            plot.right(),
            plot.bottom()
            - plot.height() * max(0.0, min(100.0, endpoint_value)) / 100.0,
        )
        if not points:
            points.append(endpoint)
        elif points[-1] != endpoint:
            points.append(endpoint)

        if self._show_fills and len(points) > 1:
            fill = QPainterPath()
            fill.moveTo(points[0])
            for point in points[1:]:
                fill.lineTo(point)
            fill.lineTo(QPointF(points[-1].x(), plot.bottom()))
            fill.lineTo(QPointF(points[0].x(), plot.bottom()))
            fill.closeSubpath()
            gradient = QLinearGradient(
                points[0].x(), plot.top(), points[0].x(), plot.bottom()
            )
            fill_color = QColor(series.color)
            fill_color.setAlpha(55)
            clear_color = QColor(series.color)
            clear_color.setAlpha(0)
            gradient.setColorAt(0.0, fill_color)
            gradient.setColorAt(1.0, clear_color)
            painter.setBrush(gradient)
            painter.setPen(Qt.PenStyle.NoPen)
            painter.drawPath(fill)

        path = QPainterPath()
        path.moveTo(points[0])
        for point in points[1:]:
            path.lineTo(point)

        glow_color = QColor(series.color)
        glow_color.setAlpha(45)
        painter.setPen(QPen(glow_color, 5.0))
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.drawPath(path)

        painter.setPen(QPen(QColor(series.color), 2.0))
        painter.drawPath(path)

        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(series.color))
        painter.drawEllipse(endpoint, 3.0, 3.0)

    def _draw_hover(
        self,
        painter: QPainter,
        plot: QRectF,
        display_time: float,
        font_metrics,
    ) -> None:
        x = self._hover_x
        series = self._hover_series
        value = self._hover_value
        wall = self._hover_wall

        painter.setPen(QPen(QColor(series.color), 1.0))
        painter.drawLine(
            QPointF(x, plot.top()), QPointF(x, plot.bottom())
        )

        point_y = (
            plot.bottom()
            - plot.height() * max(0.0, min(100.0, value)) / 100.0
        )
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(series.color))
        painter.drawEllipse(QRectF(x - 3.5, point_y - 3.5, 7.0, 7.0))

        label = (
            time.strftime("%H:%M", time.localtime(wall)) if wall else f"{value:.0f}s"
        )
        text = f"{series.label}: {value:.0f}% · {label}"
        text_width = font_metrics.horizontalAdvance(text) + 14
        text_height = 18
        tx = x - text_width / 2.0
        if tx < 2:
            tx = 2.0
        elif tx + text_width > self.width() - 2:
            tx = self.width() - 2 - text_width
        ty = plot.top() - text_height - 6
        if ty < 2:
            ty = plot.bottom() + 6

        painter.setPen(QPen(QColor(Colors.POPUP_BORDER), 1))
        painter.setBrush(QColor(Colors.POPUP_BG))
        painter.drawRoundedRect(
            QRectF(tx, ty, text_width, text_height), 5.0, 5.0
        )
        painter.setPen(QColor(Colors.TEXT_PRIMARY))
        bold = QFont()
        bold.setBold(True)
        painter.setFont(bold)
        painter.drawText(
            QRectF(tx + 7, ty, text_width - 14, text_height),
            Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft,
            text,
        )
        painter.setFont(QFont())
        painter.setPen(QColor(series.color))

    def _sample_at_x(self, x: float):
        if not self._series:
            return None
        plot = QRectF(self.rect()).adjusted(2, 14, -3, -2)
        now = time.monotonic()
        display_time = now - self._sample_interval
        span = (self._history_len - 1) * self._sample_interval
        start_time = display_time - span
        width = plot.width()
        if width <= 0:
            return None
        target = start_time + (x - plot.left()) / width * span
        best = None
        for series in self._series:
            samples = series.samples
            if not samples:
                continue
            idx = min(range(len(samples)), key=lambda i: abs(samples[i][0] - target))
            ts, value = samples[idx]
            dist = abs(ts - target)
            if best is None or dist < best[0]:
                best = (dist, series, ts, value)
        if best is None:
            return None
        _, series, ts, value = best
        wall = self._wall_ref + (ts - self._mono_ref) if self._mono_ref else 0.0
        return series, ts, value, wall

    def mouseMoveEvent(self, event) -> None:
        hit = self._sample_at_x(event.position().x())
        if hit is None:
            self._hover_x = None
            self._hover_series = None
            self.update()
            return
        series, _ts, value, wall = hit
        self._hover_x = event.position().x()
        self._hover_series = series
        self._hover_value = value
        self._hover_wall = wall
        self.update()

    def leaveEvent(self, event) -> None:
        self._hover_x = None
        self._hover_series = None
        self.update()
        super().leaveEvent(event)
