from __future__ import annotations

import math
from functools import lru_cache

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import (
    QColor,
    QIcon,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
)

from .theme import Colors


def _make_pixmap(size: int, draw_fn) -> QPixmap:
    dpr = 2
    px = QPixmap(size * dpr, size * dpr)
    px.setDevicePixelRatio(dpr)
    px.fill(Qt.GlobalColor.transparent)
    p = QPainter(px)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    draw_fn(p, float(size))
    p.end()
    return px


def _pen(color: str | QColor, width: float = 1.6) -> QPen:
    pen = QPen(QColor(color) if isinstance(color, str) else color)
    pen.setWidthF(width)
    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
    pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
    return pen


@lru_cache(maxsize=128)
def get_icon(name: str, color: str = Colors.TEXT_PRIMARY, size: int = 16) -> QIcon:
    """Return a crisp, HiDPI-ready vector QIcon."""

    def draw(p: QPainter, s: float) -> None:
        m = s / 16.0
        p.setPen(_pen(color, 1.55 * m))
        p.setBrush(Qt.BrushStyle.NoBrush)

        if name == "key":
            p.drawEllipse(QRectF(2.5 * m, 5.5 * m, 5.0 * m, 5.0 * m))
            p.drawLine(QPointF(7.5 * m, 8.0 * m), QPointF(14.0 * m, 8.0 * m))
            p.drawLine(QPointF(11.5 * m, 8.0 * m), QPointF(11.5 * m, 10.5 * m))
            p.drawLine(QPointF(14.0 * m, 8.0 * m), QPointF(14.0 * m, 10.5 * m))

        elif name == "chevron-down":
            path = QPainterPath()
            path.moveTo(4.0 * m, 6.0 * m)
            path.lineTo(8.0 * m, 10.0 * m)
            path.lineTo(12.0 * m, 6.0 * m)
            p.drawPath(path)

        elif name == "chevron-up":
            path = QPainterPath()
            path.moveTo(4.0 * m, 10.0 * m)
            path.lineTo(8.0 * m, 6.0 * m)
            path.lineTo(12.0 * m, 10.0 * m)
            p.drawPath(path)

        elif name == "chevron-right":
            path = QPainterPath()
            path.moveTo(6.0 * m, 4.0 * m)
            path.lineTo(10.0 * m, 8.0 * m)
            path.lineTo(6.0 * m, 12.0 * m)
            p.drawPath(path)

        elif name == "download":
            p.drawLine(QPointF(8.0 * m, 2.5 * m), QPointF(8.0 * m, 10.0 * m))
            p.drawLine(QPointF(5.0 * m, 7.5 * m), QPointF(8.0 * m, 10.5 * m))
            p.drawLine(QPointF(8.0 * m, 10.5 * m), QPointF(11.0 * m, 7.5 * m))
            p.drawLine(QPointF(3.0 * m, 13.0 * m), QPointF(13.0 * m, 13.0 * m))

        elif name == "upload":
            p.drawLine(QPointF(8.0 * m, 10.5 * m), QPointF(8.0 * m, 3.0 * m))
            p.drawLine(QPointF(5.0 * m, 6.0 * m), QPointF(8.0 * m, 3.0 * m))
            p.drawLine(QPointF(8.0 * m, 3.0 * m), QPointF(11.0 * m, 6.0 * m))
            p.drawLine(QPointF(3.0 * m, 13.0 * m), QPointF(13.0 * m, 13.0 * m))

        elif name == "thermometer":
            p.drawRoundedRect(QRectF(6.0 * m, 2.0 * m, 4.0 * m, 9.0 * m), 2.0 * m, 2.0 * m)
            p.drawEllipse(QRectF(4.5 * m, 9.0 * m, 7.0 * m, 7.0 * m))
            p.drawLine(QPointF(8.0 * m, 5.0 * m), QPointF(8.0 * m, 12.0 * m))

        elif name == "shield":
            path = QPainterPath()
            path.moveTo(8.0 * m, 2.0 * m)
            path.lineTo(13.0 * m, 4.2 * m)
            path.lineTo(13.0 * m, 8.2 * m)
            path.quadTo(13.0 * m, 12.2 * m, 8.0 * m, 14.2 * m)
            path.quadTo(3.0 * m, 12.2 * m, 3.0 * m, 8.2 * m)
            path.lineTo(3.0 * m, 4.2 * m)
            path.closeSubpath()
            p.drawPath(path)

        elif name == "shield-check":
            path = QPainterPath()
            path.moveTo(8.0 * m, 2.0 * m)
            path.lineTo(13.0 * m, 4.2 * m)
            path.lineTo(13.0 * m, 8.2 * m)
            path.quadTo(13.0 * m, 12.2 * m, 8.0 * m, 14.2 * m)
            path.quadTo(3.0 * m, 12.2 * m, 3.0 * m, 8.2 * m)
            path.lineTo(3.0 * m, 4.2 * m)
            path.closeSubpath()
            p.drawPath(path)
            ck = QPainterPath()
            ck.moveTo(5.6 * m, 8.2 * m)
            ck.lineTo(7.3 * m, 9.9 * m)
            ck.lineTo(10.6 * m, 6.4 * m)
            p.drawPath(ck)

        elif name == "globe":
            p.drawEllipse(QRectF(2.5 * m, 2.5 * m, 11.0 * m, 11.0 * m))
            p.drawEllipse(QRectF(5.5 * m, 2.5 * m, 5.0 * m, 11.0 * m))
            p.drawLine(QPointF(2.7 * m, 8.0 * m), QPointF(13.3 * m, 8.0 * m))

        elif name == "settings":
            p.drawEllipse(QRectF(5.6 * m, 5.6 * m, 4.8 * m, 4.8 * m))
            for index in range(8):
                angle = math.pi * index / 4.0
                p.drawLine(
                    QPointF(
                        8.0 * m + math.cos(angle) * 5.7 * m,
                        8.0 * m + math.sin(angle) * 5.7 * m,
                    ),
                    QPointF(
                        8.0 * m + math.cos(angle) * 7.1 * m,
                        8.0 * m + math.sin(angle) * 7.1 * m,
                    ),
                )

        elif name == "refresh":
            p.drawArc(QRectF(3.0 * m, 3.0 * m, 10.0 * m, 10.0 * m), 35 * 16, 285 * 16)
            arr = QPainterPath()
            arr.moveTo(11.2 * m, 2.8 * m)
            arr.lineTo(13.2 * m, 4.8 * m)
            arr.lineTo(10.5 * m, 5.4 * m)
            p.drawPath(arr)

        elif name == "copy":
            p.drawRoundedRect(QRectF(5.5 * m, 5.5 * m, 7.5 * m, 8.0 * m), 1.5 * m, 1.5 * m)
            path = QPainterPath()
            path.moveTo(10.5 * m, 5.5 * m)
            path.lineTo(10.5 * m, 3.5 * m)
            path.quadTo(10.5 * m, 2.5 * m, 9.5 * m, 2.5 * m)
            path.lineTo(4.0 * m, 2.5 * m)
            path.quadTo(3.0 * m, 2.5 * m, 3.0 * m, 3.5 * m)
            path.lineTo(3.0 * m, 9.5 * m)
            path.quadTo(3.0 * m, 10.5 * m, 4.0 * m, 10.5 * m)
            path.lineTo(5.5 * m, 10.5 * m)
            p.drawPath(path)

        elif name == "power":
            p.drawArc(QRectF(3.2 * m, 3.5 * m, 9.6 * m, 9.6 * m), 130 * 16, 280 * 16)
            p.drawLine(QPointF(8.0 * m, 2.2 * m), QPointF(8.0 * m, 7.2 * m))

        elif name == "play":
            path = QPainterPath()
            path.moveTo(5.0 * m, 3.5 * m)
            path.lineTo(12.5 * m, 8.0 * m)
            path.lineTo(5.0 * m, 12.5 * m)
            path.closeSubpath()
            p.setBrush(QColor(color))
            p.drawPath(path)

        elif name == "stop":
            p.setBrush(QColor(color))
            p.drawRoundedRect(QRectF(4.2 * m, 4.2 * m, 7.6 * m, 7.6 * m), 1.4 * m, 1.4 * m)

        elif name == "pause":
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(color))
            p.drawRoundedRect(QRectF(4.3 * m, 3.6 * m, 2.4 * m, 8.8 * m), 0.8 * m, 0.8 * m)
            p.drawRoundedRect(QRectF(9.3 * m, 3.6 * m, 2.4 * m, 8.8 * m), 0.8 * m, 0.8 * m)

        elif name == "record":
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(color))
            p.drawEllipse(QRectF(4.0 * m, 4.0 * m, 8.0 * m, 8.0 * m))

        elif name in ("mic", "mic-off"):
            p.drawRoundedRect(QRectF(6.0 * m, 2.0 * m, 4.0 * m, 7.0 * m), 2.0 * m, 2.0 * m)
            p.drawArc(QRectF(4.0 * m, 4.5 * m, 8.0 * m, 6.5 * m), 180 * 16, 180 * 16)
            p.drawLine(QPointF(8.0 * m, 11.0 * m), QPointF(8.0 * m, 13.8 * m))
            p.drawLine(QPointF(5.8 * m, 13.8 * m), QPointF(10.2 * m, 13.8 * m))
            if name == "mic-off":
                p.drawLine(QPointF(3.0 * m, 3.0 * m), QPointF(13.0 * m, 13.0 * m))

        elif name == "broadcast":
            p.setBrush(QColor(color))
            p.drawEllipse(QRectF(6.5 * m, 6.5 * m, 3.0 * m, 3.0 * m))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawArc(QRectF(4.2 * m, 4.2 * m, 7.6 * m, 7.6 * m), 135 * 16, 90 * 16)
            p.drawArc(QRectF(4.2 * m, 4.2 * m, 7.6 * m, 7.6 * m), -45 * 16, 90 * 16)
            p.drawArc(QRectF(2.0 * m, 2.0 * m, 12.0 * m, 12.0 * m), 135 * 16, 90 * 16)
            p.drawArc(QRectF(2.0 * m, 2.0 * m, 12.0 * m, 12.0 * m), -45 * 16, 90 * 16)

        elif name == "lock":
            p.drawRoundedRect(QRectF(3.5 * m, 7.2 * m, 9.0 * m, 6.3 * m), 1.6 * m, 1.6 * m)
            path = QPainterPath()
            path.moveTo(5.5 * m, 7.2 * m)
            path.lineTo(5.5 * m, 5.2 * m)
            path.arcTo(QRectF(5.5 * m, 2.7 * m, 5.0 * m, 5.0 * m), 180, -180)
            path.lineTo(10.5 * m, 7.2 * m)
            p.drawPath(path)

        elif name == "launch":
            p.drawRoundedRect(QRectF(3.0 * m, 4.5 * m, 8.5 * m, 8.5 * m), 1.6 * m, 1.6 * m)
            path = QPainterPath()
            path.moveTo(8.5 * m, 3.0 * m)
            path.lineTo(13.0 * m, 3.0 * m)
            path.lineTo(13.0 * m, 7.5 * m)
            p.drawPath(path)
            p.drawLine(QPointF(7.5 * m, 8.5 * m), QPointF(12.8 * m, 3.2 * m))

        elif name == "gpu":
            p.drawRoundedRect(QRectF(4.0 * m, 4.0 * m, 8.0 * m, 8.0 * m), 1.4 * m, 1.4 * m)
            p.drawRect(QRectF(6.2 * m, 6.2 * m, 3.6 * m, 3.6 * m))
            for pos in (6.0, 10.0):
                p.drawLine(QPointF(pos * m, 2.2 * m), QPointF(pos * m, 4.0 * m))
                p.drawLine(QPointF(pos * m, 12.0 * m), QPointF(pos * m, 13.8 * m))
                p.drawLine(QPointF(2.2 * m, pos * m), QPointF(4.0 * m, pos * m))
                p.drawLine(QPointF(12.0 * m, pos * m), QPointF(13.8 * m, pos * m))

        elif name == "monitor":
            p.drawRoundedRect(
                QRectF(1.8 * m, 2.5 * m, 12.4 * m, 9.0 * m), 1.2 * m, 1.2 * m
            )
            p.drawLine(QPointF(8.0 * m, 11.5 * m), QPointF(8.0 * m, 14.0 * m))
            p.drawLine(QPointF(5.3 * m, 14.0 * m), QPointF(10.7 * m, 14.0 * m))

        elif name == "activity":
            pts = [
                QPointF(2.0 * m, 8.5 * m),
                QPointF(4.6 * m, 8.5 * m),
                QPointF(6.3 * m, 3.5 * m),
                QPointF(9.3 * m, 12.5 * m),
                QPointF(11.2 * m, 7.0 * m),
                QPointF(14.0 * m, 7.0 * m),
            ]
            for i in range(len(pts) - 1):
                p.drawLine(pts[i], pts[i + 1])

        elif name == "eye" or name == "eye-off":
            path = QPainterPath()
            path.moveTo(1.5 * m, 8.0 * m)
            path.quadTo(8.0 * m, 1.0 * m, 14.5 * m, 8.0 * m)
            path.quadTo(8.0 * m, 15.0 * m, 1.5 * m, 8.0 * m)
            p.drawPath(path)
            p.drawEllipse(QRectF(5.8 * m, 5.8 * m, 4.4 * m, 4.4 * m))
            if name == "eye-off":
                p.drawLine(QPointF(2.5 * m, 13.5 * m), QPointF(13.5 * m, 2.5 * m))

        elif name == "close":
            p.drawLine(QPointF(4.2 * m, 4.2 * m), QPointF(11.8 * m, 11.8 * m))
            p.drawLine(QPointF(11.8 * m, 4.2 * m), QPointF(4.2 * m, 11.8 * m))

        elif name == "dot":
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(color))
            p.drawEllipse(QRectF(4.5 * m, 4.5 * m, 7.0 * m, 7.0 * m))

        elif name == "battery":
            p.drawRoundedRect(QRectF(3.0 * m, 4.0 * m, 8.0 * m, 8.0 * m), 1.0 * m, 1.0 * m)
            p.drawRect(QRectF(11.0 * m, 6.0 * m, 2.0 * m, 5.0 * m))
            p.drawLine(QPointF(5.0 * m, 5.5 * m), QPointF(5.0 * m, 10.5 * m))
            p.drawLine(QPointF(7.0 * m, 5.5 * m), QPointF(7.0 * m, 10.5 * m))
            p.drawLine(QPointF(9.0 * m, 5.5 * m), QPointF(9.0 * m, 10.5 * m))

        elif name == "mouse":
            p.drawEllipse(QRectF(3.0 * m, 5.0 * m, 10.0 * m, 8.0 * m))
            p.drawLine(QPointF(8.0 * m, 5.0 * m), QPointF(11.0 * m, 2.0 * m))

        elif name == "keyboard":
            p.drawRoundedRect(QRectF(3.0 * m, 4.0 * m, 10.0 * m, 8.0 * m), 0.8 * m, 0.8 * m)
            p.drawLine(QPointF(5.0 * m, 6.0 * m), QPointF(7.0 * m, 6.0 * m))
            p.drawLine(QPointF(5.0 * m, 8.0 * m), QPointF(9.0 * m, 8.0 * m))

        elif name == "headset":
            p.drawArc(QRectF(3.0 * m, 2.0 * m, 10.0 * m, 8.0 * m), 180 * 16, 180 * 16)
            p.drawEllipse(QRectF(2.0 * m, 7.0 * m, 4.0 * m, 4.0 * m))
            p.drawEllipse(QRectF(10.0 * m, 7.0 * m, 4.0 * m, 4.0 * m))

        elif name == "gamepad":
            p.drawRoundedRect(QRectF(3.0 * m, 3.0 * m, 10.0 * m, 8.0 * m), 1.5 * m, 1.5 * m)
            p.drawEllipse(QRectF(5.5 * m, 5.0 * m, 2.5 * m, 2.5 * m))
            p.drawEllipse(QRectF(8.0 * m, 5.0 * m, 2.5 * m, 2.5 * m))

        elif name == "speaker":
            p.drawRoundedRect(QRectF(3.0 * m, 4.0 * m, 10.0 * m, 8.0 * m), 1.0 * m, 1.0 * m)
            p.drawEllipse(QRectF(7.0 * m, 7.0 * m, 2.0 * m, 2.0 * m))
            p.drawArc(QRectF(11.0 * m, 5.0 * m, 4.0 * m, 6.0 * m), -60 * 16, 120 * 16)

        elif name == "phone":
            p.drawRoundedRect(QRectF(5.0 * m, 2.0 * m, 6.0 * m, 12.0 * m), 1.0 * m, 1.0 * m)
            p.drawRect(QRectF(6.5 * m, 4.0 * m, 3.0 * m, 1.5 * m))

        elif name == "bluetooth":
            p.drawLine(QPointF(5.0 * m, 4.0 * m), QPointF(5.0 * m, 12.0 * m))
            p.drawLine(QPointF(5.0 * m, 4.0 * m), QPointF(9.0 * m, 7.0 * m))
            p.drawLine(QPointF(5.0 * m, 12.0 * m), QPointF(9.0 * m, 9.0 * m))

        elif name == "usb":
            p.drawEllipse(QRectF(7.0 * m, 11.0 * m, 2.0 * m, 2.0 * m))
            p.drawLine(QPointF(8.0 * m, 11.0 * m), QPointF(8.0 * m, 4.0 * m))
            p.drawLine(QPointF(8.0 * m, 6.0 * m), QPointF(4.0 * m, 8.5 * m))
            p.drawLine(QPointF(8.0 * m, 6.0 * m), QPointF(12.0 * m, 8.5 * m))

        elif name == "plug":
            p.drawRoundedRect(QRectF(6.0 * m, 2.0 * m, 4.0 * m, 6.0 * m), 0.8 * m, 0.8 * m)
            p.drawRect(QRectF(5.0 * m, 8.0 * m, 6.0 * m, 3.0 * m))

    return QIcon(_make_pixmap(size, draw))
