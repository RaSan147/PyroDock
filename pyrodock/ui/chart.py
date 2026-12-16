from __future__ import annotations

import math
import statistics
import time
from collections.abc import Sequence
from dataclasses import dataclass

from PySide6.QtCore import QPointF, QRectF, QSize, Qt, QTimer
from PySide6.QtGui import QColor, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import QWidget


Sample = tuple[float, float]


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
        return samples[-1][1] if samples else None
    if following is None:
        return previous[1]

    duration = max(0.001, following[0] - previous[0])
    progress = max(0.0, min(1.0, (display_time - previous[0]) / duration))
    eased = 1.0 - (1.0 - progress) ** 3
    return previous[1] + (following[1] - previous[1]) * eased


class HistoryChart(QWidget):
    def __init__(
        self,
        series: Sequence[tuple[str, str]],
        scale_label: str,
        *,
        history_len: int = 60,
        sample_interval: float = 1.0,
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
        self._display_interval = sample_interval
        self.setFixedHeight(68)
        self.setAccessibleName("Usage history chart")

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
        intervals = [
            later[0] - earlier[0]
            for earlier, later in zip(
                self._series[0].samples, self._series[0].samples[1:]
            )
            if self._sample_interval * 0.5
            <= later[0] - earlier[0]
        ]
        if intervals:
            self._display_interval = statistics.median(intervals[-5:])
        self.update()

    def set_scale_label(self, label: str) -> None:
        if label == self._scale_label:
            return
        self._scale_label = label
        self.update()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        plot = QRectF(self.rect()).adjusted(2, 14, -3, -2)

        font_metrics = painter.fontMetrics()
        legend_x = 2
        for series in self._series:
            painter.setPen(QColor(series.color))
            painter.drawText(legend_x, 11, series.label)
            legend_x += font_metrics.horizontalAdvance(series.label) + 12

        painter.setPen(QColor(160, 165, 180))
        painter.drawText(
            self.width() - 3 - font_metrics.horizontalAdvance(self._scale_label),
            11,
            self._scale_label,
        )

        painter.setPen(QPen(QColor(255, 255, 255, 28), 1))
        for fraction in (0.0, 0.25, 0.5, 0.75, 1.0):
            y = plot.bottom() - plot.height() * fraction
            painter.drawLine(QPointF(plot.left(), y), QPointF(plot.right(), y))

        now = time.monotonic()
        display_time = now - self._display_interval
        span = (self._history_len - 1) * self._display_interval
        for series in self._series:
            self._draw_series(painter, plot, series, display_time, span)

    @staticmethod
    def _draw_series(
        painter: QPainter,
        plot: QRectF,
        series: GraphSeries,
        display_time: float,
        span: float,
    ) -> None:
        if not series.samples:
            return

        path = QPainterPath()
        started = False
        last_visible: Sample | None = None
        width = plot.width()
        for timestamp, value in series.samples:
            if timestamp > display_time:
                break
            ratio = 1.0 - (display_time - timestamp) / span
            if ratio < 0:
                continue
            point = QPointF(
                plot.left() + width * ratio,
                plot.bottom() - plot.height() * max(0.0, min(100.0, value)) / 100.0,
            )
            if started:
                path.lineTo(point)
            else:
                path.moveTo(point)
                started = True
            last_visible = (timestamp, value)

        if last_visible is not None:
            value = interpolate_delayed_value(series.samples, display_time)
            if value is not None:
                path.lineTo(
                    QPointF(
                        plot.right(),
                        plot.bottom()
                        - plot.height() * max(0.0, min(100.0, value)) / 100.0,
                    )
                )
        else:
            value = series.samples[-1][1]
            path.moveTo(
                QPointF(
                    plot.right(),
                    plot.bottom()
                    - plot.height() * max(0.0, min(100.0, value)) / 100.0,
                )
            )

        painter.setPen(QPen(QColor(series.color), 1.5))
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.drawPath(path)
