from __future__ import annotations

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

from PySide6.QtSvg import QSvgRenderer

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


GEAR_SVG_TEMPLATE = (
    r'''<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg"><path d="M15 12C15 13.6569 13.6569 15 12 15C10.3431 15 9 13.6569 9 12C9 10.3431 10.3431 9 12 9C13.6569 9 15 10.3431 15 12Z" stroke="{color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/><path d="M12.9046 3.06005C12.6988 3 12.4659 3 12 3C11.5341 3 11.3012 3 11.0954 3.06005C10.7942 3.14794 10.5281 3.32808 10.3346 3.57511C10.2024 3.74388 10.1159 3.96016 9.94291 4.39272C9.69419 5.01452 9.00393 5.33471 8.36857 5.123L7.79779 4.93281C7.3929 4.79785 7.19045 4.73036 6.99196 4.7188C6.70039 4.70181 6.4102 4.77032 6.15701 4.9159C5.98465 5.01501 5.83376 5.16591 5.53197 5.4677C5.21122 5.78845 5.05084 5.94882 4.94896 6.13189C4.79927 6.40084 4.73595 6.70934 4.76759 7.01551C4.78912 7.2239 4.87335 7.43449 5.04182 7.85566C5.30565 8.51523 5.05184 9.26878 4.44272 9.63433L4.16521 9.80087C3.74031 10.0558 3.52786 10.1833 3.37354 10.3588C3.23698 10.5141 3.13401 10.696 3.07109 10.893C3 11.1156 3 11.3658 3 11.8663C3 12.4589 3 12.7551 3.09462 13.0088C3.17823 13.2329 3.31422 13.4337 3.49124 13.5946C3.69158 13.7766 3.96395 13.8856 4.50866 14.1035C5.06534 14.3261 5.35196 14.9441 5.16236 15.5129L4.94721 16.1584C4.79819 16.6054 4.72367 16.829 4.7169 17.0486C4.70875 17.3127 4.77049 17.5742 4.89587 17.8067C5.00015 18.0002 5.16678 18.1668 5.5 18.5C5.83323 18.8332 5.99985 18.9998 6.19325 19.1041C6.4258 19.2295 6.68733 19.2913 6.9514 19.2831C7.17102 19.2763 7.39456 19.2018 7.84164 19.0528L8.36862 18.8771C9.00393 18.6654 9.6942 18.9855 9.94291 19.6073C10.1159 20.0398 10.2024 20.2561 10.3346 20.4249C10.5281 20.6719 10.7942 20.8521 11.0954 20.94C11.3012 21 11.5341 21 12 21C12.4659 21 12.6988 21 12.9046 20.94C13.2058 20.8521 13.4719 20.6719 13.6654 20.4249C13.7976 20.2561 13.8841 20.0398 14.0571 19.6073C14.3058 18.9855 14.9961 18.6654 15.6313 18.8773L16.1579 19.0529C16.605 19.2019 16.8286 19.2764 17.0482 19.2832C17.3123 19.2913 17.5738 19.2296 17.8063 19.1042C17.9997 18.9999 18.1664 18.8333 18.4996 18.5001C18.8328 18.1669 18.9994 18.0002 19.1037 17.8068C19.2291 17.5743 19.2908 17.3127 19.2827 17.0487C19.2759 16.8291 19.2014 16.6055 19.0524 16.1584L18.8374 15.5134C18.6477 14.9444 18.9344 14.3262 19.4913 14.1035C20.036 13.8856 20.3084 13.7766 20.5088 13.5946C20.6858 13.4337 20.8218 13.2329 20.9054 13.0088C21 12.7551 21 12.4589 21 11.8663C21 11.3658 21 11.1156 20.9289 10.893C20.866 10.696 20.763 10.5141 20.6265 10.3588C20.4721 10.1833 20.2597 10.0558 19.8348 9.80087L19.5569 9.63416C18.9478 9.26867 18.6939 8.51514 18.9578 7.85558C19.1262 7.43443 19.2105 7.22383 19.232 7.01543C19.2636 6.70926 19.2003 6.40077 19.0506 6.13181C18.9487 5.94875 18.7884 5.78837 18.4676 5.46762C18.1658 5.16584 18.0149 5.01494 17.8426 4.91583C17.5894 4.77024 17.2992 4.70174 17.0076 4.71872C16.8091 4.73029 16.6067 4.79777 16.2018 4.93273L15.6314 5.12287C14.9961 5.33464 14.3058 5.0145 14.0571 4.39272C13.8841 3.96016 13.7976 3.74388 13.6654 3.57511C13.4719 3.32808 13.2058 3.14794 12.9046 3.06005Z" stroke="{color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
'''
)


def _gear_pixmap(color: str, size: int) -> QPixmap:
    dpr = 2
    px = QPixmap(size * dpr, size * dpr)
    px.setDevicePixelRatio(dpr)
    px.fill(Qt.GlobalColor.transparent)
    painter = QPainter(px)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    QSvgRenderer(GEAR_SVG_TEMPLATE.replace('{color}', color).encode('utf-8')).render(
        painter, QRectF(0, 0, size, size)
    )
    painter.end()
    return px


@lru_cache(maxsize=128)
def get_icon(name: str, color: str = Colors.TEXT_PRIMARY, size: int = 16) -> QIcon:
    """Return a crisp, HiDPI-ready vector QIcon."""

    if name in ("gear", "settings"):
        return QIcon(_gear_pixmap(color, size))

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
            p.save()
            p.translate(8.0 * m, 8.0 * m)
            for index in range(8):
                p.save()
                p.rotate(index * 45.0)
                p.drawRoundedRect(
                    QRectF(-1.15 * m, -7.5 * m, 2.3 * m, 4.4 * m),
                    0.9 * m,
                    0.9 * m,
                )
                p.restore()
            p.restore()
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.setPen(_pen(color, 1.55 * m))
            p.drawEllipse(QRectF(4.0 * m, 4.0 * m, 8.0 * m, 8.0 * m))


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
