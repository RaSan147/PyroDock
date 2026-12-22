from __future__ import annotations

from typing import Callable

from PySide6.QtCore import (
    QEvent,
    QPoint,
    QPropertyAnimation,
    QRectF,
    QSize,
    QStringListModel,
    Qt,
    Signal,
    Property,
)
from PySide6.QtCore import QEasingCurve
from PySide6.QtGui import (
    QColor,
    QGuiApplication,
    QKeyEvent,
    QMouseEvent,
    QPainter,
    QPen,
    QWheelEvent,
)
from PySide6.QtWidgets import (
    QComboBox,
    QCompleter,
    QFrame,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QSizePolicy,
    QSlider,
    QToolTip,
    QVBoxLayout,
    QAbstractButton,
    QWidget,
)

from .icons import get_icon
from .theme import Colors, PLEX_FAMILY


class NoWheelComboBox(QComboBox):
    def wheelEvent(self, event: QWheelEvent) -> None:
        event.ignore()


def search_rank(label: str, query: str) -> int | None:
    """Lower is a better hit: label prefix, then leading word initials, then anywhere."""
    query = query.strip().lower()
    if not query:
        return 2
    folded = label.lower()
    if folded.startswith(query):
        return 0
    initials = "".join(word[0] for word in "".join(
        ch if ch.isalnum() else " " for ch in folded
    ).split())
    if initials.startswith(query):
        return 1
    if query in folded:
        return 2
    return None


class SearchableComboBox(NoWheelComboBox):
    """Editable combo that filters its items as you type. The typed text is
    never inserted as a new item; leaving the field restores the last choice
    when nothing matches. Completions are ordered by prefix, then initials,
    then a match anywhere in the label."""

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.setEditable(True)
        self.setInsertPolicy(QComboBox.InsertPolicy.NoInsert)
        self._completion_model = QStringListModel(self)
        completer = QCompleter(self._completion_model, self)
        completer.setCaseSensitivity(Qt.CaseSensitivity.CaseInsensitive)
        completer.setCompletionMode(QCompleter.CompletionMode.PopupCompletion)
        self.setCompleter(completer)
        edit = self.lineEdit()
        if edit is not None:
            edit.textEdited.connect(self._refilter)
            edit.editingFinished.connect(self._commit_or_revert)

    def _ranked(self, query: str) -> list[tuple[int, int, str]]:
        ranked: list[tuple[int, int, str]] = []
        for index in range(self.count()):
            label = self.itemText(index)
            rank = search_rank(label, query)
            if rank is not None:
                ranked.append((rank, index, label))
        ranked.sort(key=lambda row: (row[0], row[1]))
        return ranked

    def _refilter(self, text: str) -> None:
        labels = [label for _rank, _index, label in self._ranked(text)]
        self._completion_model.setStringList(labels)
        completer = self.completer()
        if completer is not None and text.strip():
            completer.complete()

    def _commit_or_revert(self) -> None:
        text = self.currentText().strip()
        index = self.findText(text, Qt.MatchFlag.MatchFixedString)
        if index < 0:
            ranked = self._ranked(text)
            index = ranked[0][1] if ranked else -1
        if index >= 0:
            self.setCurrentIndex(index)
        else:
            self.setCurrentIndex(max(self.currentIndex(), 0))


class NoWheelSlider(QSlider):
    def wheelEvent(self, event: QWheelEvent) -> None:
        event.ignore()


class ToggleSwitch(QAbstractButton):
    def __init__(self, checked: bool = False, parent: QWidget | None = None):
        super().__init__(parent)
        self.setCheckable(True)
        self.setChecked(checked)
        self.setFixedSize(36, 20)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_NoSystemBackground, True)
        self._hover = False
        self._progress = 1.0 if checked else 0.0
        self._anim = QPropertyAnimation(self, b"progress", self)
        self._anim.setDuration(140)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)

    def changeEvent(self, event) -> None:
        super().changeEvent(event)
        if event.type() == QEvent.Type.EnabledChange:
            self.update()

    def enterEvent(self, event) -> None:
        self._hover = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:
        self._hover = False
        self.update()
        super().leaveEvent(event)

    def mouseReleaseEvent(self, event) -> None:
        super().mouseReleaseEvent(event)
        if self.isChecked():
            self._animate_to(1.0)
        else:
            self._animate_to(0.0)

    def _animate_to(self, value: float) -> None:
        self._anim.stop()
        self._anim.setStartValue(self._progress)
        self._anim.setEndValue(value)
        self._anim.start()

    def get_progress(self) -> float:
        return self._progress

    def set_progress(self, value: float) -> None:
        self._progress = max(0.0, min(1.0, value))
        self.update()

    progress = Property(float, get_progress, set_progress)

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        track = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        radius = track.height() / 2.0
        if self.isChecked():
            track_color = QColor(Colors.ACCENT)
        elif self._hover:
            track_color = QColor(Colors.SURFACE_HOVER)
        else:
            track_color = QColor(Colors.BORDER_STRONG)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(track_color)
        painter.drawRoundedRect(track, radius, radius)

        pad = 3.0
        knob_size = self.height() - pad * 2.0
        knob_x = pad + self._progress * (self.width() - knob_size - pad * 2.0)
        knob = QRectF(knob_x, pad, knob_size, knob_size)
        painter.setBrush(QColor("#ffffff"))
        painter.setPen(Qt.PenStyle.NoPen)
        painter.drawEllipse(knob)
        if not self.isEnabled():
            painter.setBrush(QColor(255, 255, 255, 120))
            painter.drawEllipse(knob)


class DragLabel(QLabel):
    def __init__(self, text: str, parent: QWidget | None = None):
        super().__init__(text, parent)
        self._drag_offset = None
        self.setCursor(Qt.CursorShape.SizeAllCursor)
        self.setToolTip("Drag to move")

    def mousePressEvent(self, event: QMouseEvent) -> None:
        if event.button() == Qt.MouseButton.LeftButton:
            window = self.window()
            handle = window.windowHandle()
            if handle is not None and handle.startSystemMove():
                event.accept()
                return
            self._drag_offset = (
                event.globalPosition().toPoint() - window.frameGeometry().topLeft()
            )
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event: QMouseEvent) -> None:
        if (
            self._drag_offset is not None
            and event.buttons() & Qt.MouseButton.LeftButton
        ):
            self.window().move(event.globalPosition().toPoint() - self._drag_offset)
            event.accept()
            return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event: QMouseEvent) -> None:
        self._drag_offset = None
        super().mouseReleaseEvent(event)


class ResizeHandle(QWidget):
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self._drag_origin: QPoint | None = None
        self._start_size: QSize | None = None
        self._start_geom = None
        self._upward = False
        self.setFixedSize(28, 28)
        self.setCursor(Qt.CursorShape.SizeFDiagCursor)
        self.setToolTip("Drag to resize")
        self.setAccessibleName("Resize dock")
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)

    def set_upward(self, upward: bool) -> None:
        self._upward = upward
        self.setCursor(
            Qt.CursorShape.SizeBDiagCursor if upward else Qt.CursorShape.SizeFDiagCursor
        )
        self.update()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        grip_color = QColor(Colors.TEXT_SECONDARY)
        grip_color.setAlpha(150)
        pen = QPen(grip_color)
        pen.setWidthF(1.5)
        pen.setCapStyle(Qt.PenCapStyle.RoundCap)
        painter.setPen(pen)
        w, h = self.width(), self.height()
        if self._upward:
            painter.drawLine(w - 13, 5, w - 5, 13)
            painter.drawLine(w - 9, 5, w - 5, 9)
        else:
            painter.drawLine(w - 13, h - 5, w - 5, h - 13)
            painter.drawLine(w - 9, h - 5, w - 5, h - 9)
        if self.hasFocus():
            bounds = self.rect().adjusted(2, 2, -2, -2)
            painter.setPen(QColor(Colors.ACCENT))
            painter.setBrush(Qt.BrushStyle.NoBrush)
            painter.drawRoundedRect(bounds, 5, 5)

    def mousePressEvent(self, event: QMouseEvent) -> None:
        if event.button() == Qt.MouseButton.LeftButton:
            window = self.window()
            handle = window.windowHandle()
            edges = Qt.Edge.RightEdge | (Qt.Edge.TopEdge if self._upward else Qt.Edge.BottomEdge)
            if handle is not None and handle.startSystemResize(edges):
                event.accept()
                return
            self._drag_origin = event.globalPosition().toPoint()
            self._start_size = window.size()
            self._start_geom = window.geometry()
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event: QMouseEvent) -> None:
        if (
            self._drag_origin is not None
            and self._start_size is not None
            and event.buttons() & Qt.MouseButton.LeftButton
        ):
            delta = event.globalPosition().toPoint() - self._drag_origin
            window = self.window()
            if self._upward and self._start_geom is not None:
                new_w = max(window.minimumWidth(), min(window.maximumWidth(), self._start_geom.width() + delta.x()))
                new_h = max(window.minimumHeight(), self._start_geom.height() - delta.y())
                new_y = self._start_geom.bottom() + 1 - new_h
                window.setGeometry(self._start_geom.x(), new_y, new_w, new_h)
            else:
                window.resize(
                    self._start_size.width() + delta.x(),
                    self._start_size.height() + delta.y(),
                )
            event.accept()
            return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event: QMouseEvent) -> None:
        self._drag_origin = None
        self._start_size = None
        self._start_geom = None
        super().mouseReleaseEvent(event)

    def keyPressEvent(self, event: QKeyEvent) -> None:
        step = 40 if event.modifiers() & Qt.KeyboardModifier.ShiftModifier else 10
        width, height = self.window().width(), self.window().height()
        if event.key() == Qt.Key.Key_Left:
            width -= step
        elif event.key() == Qt.Key.Key_Right:
            width += step
        elif event.key() == Qt.Key.Key_Up:
            height -= step
        elif event.key() == Qt.Key.Key_Down:
            height += step
        else:
            super().keyPressEvent(event)
            return
        self.window().resize(width, height)
        event.accept()


class ActionButton(QPushButton):
    def __init__(self, icon_name: str, tooltip: str, parent: QWidget | None = None):
        super().__init__(parent)
        self._icon_name = icon_name
        self.setIcon(get_icon(icon_name, Colors.TEXT_SECONDARY, 14))
        self.setIconSize(QSize(14, 14))
        self.setToolTip(tooltip)
        self.setObjectName("ActionButton")
        self.setFixedSize(24, 24)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def set_icon(self, icon_name: str, color: str = Colors.TEXT_SECONDARY) -> None:
        self._icon_name = icon_name
        self.setIcon(get_icon(icon_name, color, 15))


class CopyableLabel(QLabel):
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self._copy_value = ""
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setToolTip("Click to copy")
        self.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)

    def set_copy_value(self, value: str) -> None:
        self._copy_value = value
        self.setEnabled(bool(value))

    def mouseReleaseEvent(self, event: QMouseEvent) -> None:
        super().mouseReleaseEvent(event)
        if event.button() == Qt.MouseButton.LeftButton and self._copy_value:
            QGuiApplication.clipboard().setText(self._copy_value)
            QToolTip.showText(event.globalPosition().toPoint(), "Copied", self)


class Tile(QFrame):
    HEIGHT = 54
    context_menu_requested = Signal(QPoint)

    def __init__(self, icon_name: str, parent: QWidget | None = None):
        super().__init__(parent)
        self.setObjectName("Tile")
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)

        self._icon_name = icon_name
        self._icon = QLabel()
        self._icon.setFixedSize(26, 26)
        self._icon.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._icon.setStyleSheet(
            f"background: {Colors.ICON_BG};"
            f"border: 1px solid {Colors.ICON_BORDER};"
            "border-radius: 8px;"
        )
        self._icon.setPixmap(get_icon(icon_name, Colors.TEXT_PRIMARY, 15).pixmap(15, 15))

        self._title = QLabel("")
        self._title.setObjectName("TileTitle")
        self._title.setMinimumWidth(0)
        self._title.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Fixed)
        self._subtitle = QLabel("")
        self._subtitle.setObjectName("TileSubtitle")
        self._subtitle.setMinimumWidth(0)
        self._subtitle.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Fixed)
        for child in (self._icon, self._title, self._subtitle):
            self._watch_context_menu(child)
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.customContextMenuRequested.connect(self.context_menu_requested)

        self._text_col = QVBoxLayout()
        self._text_col.setContentsMargins(0, 0, 0, 0)
        self._text_col.setSpacing(0)
        self._text_col.addWidget(self._title)
        self._text_col.addWidget(self._subtitle)

        self._actions = QHBoxLayout()
        self._actions.setContentsMargins(0, 0, 0, 0)
        self._actions.setSpacing(2)

        self._outer = QVBoxLayout(self)
        self._outer.setContentsMargins(8, 5, 6, 5)
        self._outer.setSpacing(3)

        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        row.setSpacing(8)
        row.addWidget(self._icon)
        row.addLayout(self._text_col, 1)
        row.addLayout(self._actions)
        self._outer.addLayout(row)
        self.setFixedHeight(self.HEIGHT)

        self._status = "muted"
        self.setProperty("status", self._status)

    def title(self, text: str) -> "Tile":
        self._title.setText(text)
        return self

    def subtitle(self, text: str) -> "Tile":
        self._subtitle.setText(text)
        return self

    def set_subtitle_widget(self, widget: QWidget) -> None:
        self._text_col.removeWidget(self._subtitle)
        self._subtitle.hide()
        self._text_col.insertWidget(1, widget)
        self._watch_context_menu(widget)

    def _resolved_icon_color(self, color: str | None = None) -> str:
        if self._status == "muted" and color is None:
            return Colors.TEXT_SECONDARY
        return color or Colors.STATUS.get(self._status, Colors.TEXT_PRIMARY)

    def icon(self, icon_name: str, color: str | None = None) -> "Tile":
        self._icon_name = icon_name
        self._icon.setPixmap(
            get_icon(icon_name, self._resolved_icon_color(color), 16).pixmap(16, 16)
        )
        return self

    def retheme(self) -> None:
        self._icon.setStyleSheet(
            f"background: {Colors.ICON_BG};"
            f"border: 1px solid {Colors.ICON_BORDER};"
            "border-radius: 8px;"
        )
        self._icon.setPixmap(
            get_icon(self._icon_name, self._resolved_icon_color(), 16).pixmap(16, 16)
        )
        for index in range(self._actions.count()):
            child = self._actions.itemAt(index).widget()
            if isinstance(child, ActionButton):
                child.set_icon(child._icon_name, Colors.TEXT_SECONDARY)

    def action(self, icon_name: str, tooltip: str, callback: Callable[[], None]) -> ActionButton:
        btn = ActionButton(icon_name, tooltip)
        btn.clicked.connect(callback)
        self._watch_context_menu(btn)
        self._actions.addWidget(btn)
        return btn

    def add_detail_widget(self, widget: QWidget) -> None:
        self._watch_context_menu(widget)
        self._outer.addWidget(widget)
        hint_h = widget.sizeHint().height()
        if hint_h < 0:
            hint_h = widget.minimumHeight() if widget.minimumHeight() > 0 else widget.height()
        self.setFixedHeight(
            self.HEIGHT + hint_h + self._outer.spacing()
        )

    def _watch_context_menu(self, widget: QWidget) -> None:
        widget.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        widget.customContextMenuRequested.connect(
            lambda pos, child=widget: self.context_menu_requested.emit(
                child.mapTo(self, pos)
            )
        )

    def set_status(self, status: str) -> "Tile":
        if status == self._status:
            return self
        self._status = status
        c = Colors.TEXT_SECONDARY if status == "muted" else Colors.STATUS.get(status, Colors.TEXT_PRIMARY)
        self._icon.setPixmap(get_icon(self._icon_name, c, 16).pixmap(16, 16))
        return self


class Pill(QPushButton):
    def __init__(self, label: str, status: str = "muted", parent: QWidget | None = None):
        super().__init__(parent)
        self.setObjectName("Pill")
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFixedHeight(24)
        self.setSizePolicy(QSizePolicy.Policy.Fixed, QSizePolicy.Policy.Fixed)
        self._label = label
        self._status = status
        self._stable_width = 0
        self._controls: list[QPushButton] = []
        self._control_specs: list[tuple[str, str]] = []
        self._controls_key: tuple = ()
        self._controls_width = 0
        self._apply()

    _CTRL_SIZE = 16
    _CTRL_GAP = 2

    def set_controls(self, controls: list[tuple[str, str, Callable, str]]) -> None:
        """controls: (icon_name, tooltip, callback, color) tiny buttons inside the pill."""
        key = tuple((c[0], c[1], c[3]) for c in controls)
        if key == self._controls_key:
            for btn, c in zip(self._controls, controls):
                btn.clicked.disconnect()
                btn.clicked.connect(lambda _=False, cb=c[2]: cb())
            return
        self._controls_key = key
        self._control_specs = []
        for btn in self._controls:
            btn.deleteLater()
        self._controls = []
        for icon, tip, cb, color in controls:
            btn = QPushButton(self)
            btn.setFlat(True)
            btn.setFixedSize(self._CTRL_SIZE, self._CTRL_SIZE)
            btn.setIcon(get_icon(icon, color, 12))
            btn.setIconSize(QSize(12, 12))
            btn.setToolTip(tip)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setStyleSheet(
                "QPushButton { background: transparent; border: none; padding: 0; }"
                "QPushButton:hover { background: rgba(255,255,255,0.18); border-radius: 8px; }"
            )
            btn.clicked.connect(lambda _=False, cb=cb: cb())
            btn.show()
            self._controls.append(btn)
            self._control_specs.append((icon, color))
        n = len(self._controls)
        self._controls_width = (
            n * self._CTRL_SIZE + (n - 1) * self._CTRL_GAP + 4 if n else 0
        )
        self.setStyleSheet(
            f"padding-right: {self._controls_width + 6}px;" if n else ""
        )
        self._stable_width = 0
        self._apply()
        self._place_controls()

    def _place_controls(self) -> None:
        x = self.width() - 6
        y = (self.height() - self._CTRL_SIZE) // 2
        for btn in reversed(self._controls):
            x -= self._CTRL_SIZE
            btn.move(x, y)
            x -= self._CTRL_GAP

    def resizeEvent(self, event) -> None:
        super().resizeEvent(event)
        self._place_controls()

    def update_state(self, label: str, status: str) -> None:
        if label == self._label and status == self._status:
            return
        self._label = label
        self._status = status
        self._apply()

    def retheme(self) -> None:
        self._apply()
        for btn, (icon, color) in zip(self._controls, self._control_specs):
            btn.setIcon(get_icon(icon, color, 12))

    def _apply(self) -> None:
        dot_color = Colors.STATUS.get(self._status, Colors.TEXT_MUTED)
        self.setIcon(get_icon("dot", dot_color, 10))
        self.setIconSize(QSize(10, 10))
        self.setText(self._label)
        self.setToolTip(f"{self._label} — {self._status}")
        self._stable_width = max(self._stable_width, self.sizeHint().width())
        self.setMinimumWidth(self._stable_width)
        self._place_controls()


class DragGrip(DragLabel):
    def __init__(self, parent: QWidget | None = None):
        super().__init__("", parent)
        self.setFixedSize(16, 22)

    def paintEvent(self, event) -> None:
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setPen(Qt.PenStyle.NoPen)
        dot_color = QColor(Colors.TEXT_SECONDARY)
        dot_color.setAlpha(140)
        p.setBrush(dot_color)
        cx = self.width() / 2.0
        cy = self.height() / 2.0
        for dx in (-2.5, 2.5):
            for dy in (-4.5, 0.0, 4.5):
                p.drawEllipse(QRectF(cx + dx - 1.1, cy + dy - 1.1, 2.2, 2.2))


class Header(QWidget):
    pill_bar_context_menu_requested = Signal(QPoint)

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.setFixedHeight(50)

        self._logo = DragGrip()

        self._pill_bar = QWidget(self)
        self._pill_bar.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self._pill_bar.setToolTip("Right-click to choose visible pills")
        self._pill_bar.setAccessibleName("Pill visibility options")
        self._pill_bar.customContextMenuRequested.connect(
            lambda pos: self.pill_bar_context_menu_requested.emit(
                self._pill_bar.mapToGlobal(pos)
            )
        )
        self._pills = QHBoxLayout(self._pill_bar)
        self._pills.setContentsMargins(0, 0, 0, 0)
        self._pills.setSpacing(6)

        self._details = QWidget(self)
        details_layout = QHBoxLayout(self._details)
        details_layout.setContentsMargins(0, 0, 0, 0)
        details_layout.setSpacing(8)

        self._ip_label = CopyableLabel()
        self._ip_label.setObjectName("TileSubtitle")
        self._ip_label.setStyleSheet(
            f"font-family: {PLEX_FAMILY}; font-size: 10px; font-weight: 500; color: {Colors.TEXT_SECONDARY};"
        )
        details_layout.addWidget(self._ip_label)
        self._ip_control = QPushButton()
        self._ip_control.setFixedSize(16, 16)
        self._ip_control.setFlat(True)
        self._ip_control.setCursor(Qt.CursorShape.PointingHandCursor)
        self._ip_control.setStyleSheet(
            "QPushButton { background: transparent; border: none; border-radius: 8px; }"
            f"QPushButton:hover {{ background: {Colors.TILE_BG_HOVER}; }}"
        )
        self._ip_control.setIconSize(QSize(12, 12))
        self._ip_control.hide()
        self._ip_icon_name = ""
        self._ip_control_callback = None
        self._ip_control.clicked.connect(self._on_ip_control_clicked)
        details_layout.addWidget(self._ip_control)

        self._network_rates_visible = False
        self._temperature_visible = False
        self._currency_visible = False
        self._rate_items: list[tuple[QLabel, str, str]] = []

        self._temperature_group, self._temperature_value = self._make_header_rate(
            details_layout, "thermometer", "warning", "GPU temperature"
        )
        self._down_group, self._down_rate = self._make_header_rate(
            details_layout, "download", "success", "Download"
        )
        self._up_group, self._up_rate = self._make_header_rate(
            details_layout, "upload", "accent", "Upload"
        )

        self._currency_label = CopyableLabel()

        center = QVBoxLayout()
        center.setContentsMargins(0, 0, 0, 0)
        center.setSpacing(2)
        center.addWidget(self._pill_bar)
        center.addWidget(self._details)

        self._chevron = QPushButton()
        self._chevron.setObjectName("ActionButton")
        self._chevron.setIcon(get_icon("chevron-down", Colors.TEXT_SECONDARY, 14))
        self._chevron.setIconSize(QSize(14, 14))
        self._chevron.setFixedSize(24, 24)
        self._chevron.setCursor(Qt.CursorShape.PointingHandCursor)
        self._chevron.setToolTip("Expand dock")
        self._chevron.setAccessibleName("Expand dock")
        self._chevron_icon_name = "chevron-down"

        outer = QHBoxLayout(self)
        outer.setContentsMargins(8, 4, 5, 3)
        outer.setSpacing(6)
        outer.addWidget(self._logo)
        outer.addLayout(center, 1)
        outer.addWidget(self._chevron)

    @property
    def chevron(self) -> QPushButton:
        return self._chevron

    def set_ip(self, text: str, copy_value: str = "") -> None:
        self._ip_label.setText(text)
        self._ip_label.set_copy_value(copy_value)
        self._ip_label.setVisible(bool(text))
        self._update_details_visibility()

    def set_ip_control(self, control) -> None:
        if control is None or not self._ip_label.text():
            self._ip_control_callback = None
            self._ip_control.hide()
            return
        icon, tooltip, callback = control
        self._ip_control_callback = callback
        self._ip_control.setIcon(get_icon(icon, Colors.TEXT_SECONDARY, 12))
        self._ip_icon_name = icon
        self._ip_control.setToolTip(tooltip)
        self._ip_control.show()

    def _on_ip_control_clicked(self) -> None:
        if self._ip_control_callback is not None:
            self._ip_control_callback()

    def set_currency(self, text: str, copy_value: str = "") -> None:
        self._currency_visible = bool(text)
        self._currency_label.setText(text)
        self._currency_label.set_copy_value(copy_value)
        self._currency_label.setVisible(self._currency_visible)
        self._update_details_visibility()

    def set_network_rates(self, rates: tuple[str, str] | None) -> None:
        self._network_rates_visible = rates is not None
        if rates is not None:
            self._down_rate.setText(rates[0])
            self._up_rate.setText(rates[1])
        self._down_group.setVisible(self._network_rates_visible)
        self._up_group.setVisible(self._network_rates_visible)
        self._update_details_visibility()

    def set_temperature(self, temperature: str | None) -> None:
        self._temperature_visible = temperature is not None
        if temperature is not None:
            self._temperature_value.setText(temperature)
        self._temperature_group.setVisible(self._temperature_visible)
        self._update_details_visibility()

    def _update_details_visibility(self) -> None:
        self._details.setVisible(
            self._network_rates_visible
            or self._temperature_visible
            or self._currency_visible
            or bool(self._ip_label.text())
        )

    def _make_header_rate(
        self, layout: QHBoxLayout, icon: str, color_role: str, label: str
    ) -> tuple[QWidget, QLabel]:
        group = QWidget(self._details)
        group_layout = QHBoxLayout(group)
        group_layout.setContentsMargins(0, 0, 0, 0)
        group_layout.setSpacing(4)
        icon_label = QLabel(group)
        icon_color = Colors.STATUS.get(color_role, Colors.TEXT_SECONDARY)
        icon_label.setPixmap(get_icon(icon, icon_color, 11).pixmap(11, 11))
        icon_label.setFixedSize(11, 11)
        icon_label.setAccessibleName(label)
        self._rate_items.append((icon_label, icon, color_role))
        rate_label = QLabel("--", group)
        rate_label.setObjectName("TileSubtitle")
        rate_label.setStyleSheet(
            f"font-family: {PLEX_FAMILY}; font-size: 10px; font-weight: 500; color: {Colors.TEXT_SECONDARY};"
        )
        rate_label.setToolTip(label)
        group_layout.addWidget(icon_label)
        group_layout.addWidget(rate_label)
        layout.addWidget(group)
        group.setVisible(False)
        return group, rate_label

    def set_chevron(self, name: str, size: int = 15) -> None:
        self._chevron_icon_name = name
        self._chevron.setIcon(get_icon(name, Colors.TEXT_SECONDARY, size))

    def retheme(self) -> None:
        rate_style = (
            f"font-family: {PLEX_FAMILY}; font-size: 10px; font-weight: 500; color: {Colors.TEXT_SECONDARY};"
        )
        self._ip_label.setStyleSheet(rate_style)
        self._currency_label.setStyleSheet(rate_style)
        self._temperature_value.setStyleSheet(rate_style)
        self._down_rate.setStyleSheet(rate_style)
        self._up_rate.setStyleSheet(rate_style)
        self._ip_control.setStyleSheet(
            "QPushButton { background: transparent; border: none; border-radius: 8px; }"
            f"QPushButton:hover {{ background: {Colors.TILE_BG_HOVER}; }}"
        )
        if self._ip_icon_name:
            self._ip_control.setIcon(
                get_icon(self._ip_icon_name, Colors.TEXT_SECONDARY, 12)
            )
        for icon_label, icon, color_role in self._rate_items:
            icon_color = Colors.STATUS.get(color_role, Colors.TEXT_SECONDARY)
            icon_label.setPixmap(get_icon(icon, icon_color, 11).pixmap(11, 11))
        self._chevron.setIcon(
            get_icon(self._chevron_icon_name, Colors.TEXT_SECONDARY, 15)
        )
        for index in range(self._pills.count()):
            item = self._pills.itemAt(index)
            widget = item.widget() if item is not None else None
            if isinstance(widget, Pill):
                widget.retheme()

    def add_pill(self) -> Pill:
        pill = Pill("", "muted")
        self._pills.addWidget(pill)
        return pill
