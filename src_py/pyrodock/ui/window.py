from __future__ import annotations

import logging

from PySide6.QtCore import (
    QEasingCurve,
    QPropertyAnimation,
    QRect,
    Qt,
    QTimer,
)
from PySide6.QtGui import (
    QColor,
    QContextMenuEvent,
    QGuiApplication,
    QPainter,
    QPainterPath,
)
from PySide6.QtWidgets import (
    QApplication,
    QHBoxLayout,
    QMenu,
    QScrollArea,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from ..config import Config
from ..core.plugin import Plugin, PluginContext
from .chrome import apply_backdrop
from .settings import SettingsPanel
from .theme import (
    Colors,
    apply_theme_colors,
    bg_with_alpha,
    build_stylesheet,
)
from .widgets import ActionButton, Header, Pill, ResizeHandle, Tile

log = logging.getLogger(__name__)

COLLAPSED_HEIGHT = 50
TILE_GAP = 5
MIN_EXPANDED_HEIGHT = 130
DEFAULT_EXPANDED_HEIGHT = 240
MIN_WIDTH = 320
DEFAULT_WIDTH = 440
MAX_WIDTH = 680


class DockWindow(QWidget):
    def __init__(self, config: Config):
        super().__init__(None)
        self._config = config
        self._plugins: list[Plugin] = []
        self._pills: dict[str, Pill] = {}
        self._tiles: list[Tile] = []
        self._plugin_tiles: dict[str, Tile] = {}
        self._active_plugin_id: str | None = None
        self._expanded = False
        self._expanded_upward = False
        self._expanded_height = 0
        self._animations = True
        self._pill_action = "plugin"
        self._settings_panel: SettingsPanel | None = None
        self._stack: QStackedWidget | None = None
        self._tiles_scroll: QScrollArea | None = None

        self.setWindowTitle("PyroDock")
        QApplication.setQuitOnLastWindowClosed(False)
        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.Tool
            | Qt.WindowType.WindowStaysOnTopHint
        )
        self.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)
        self.setMinimumSize(MIN_WIDTH, COLLAPSED_HEIGHT)
        self.setMaximumWidth(MAX_WIDTH)
        theme = str(self._config.get("app", "theme", default="dark"))
        accent = str(self._config.get("app", "accent", default="blue"))
        self._opacity = float(self._config.get("app", "opacity", default=0.86))
        self._backdrop = str(
            self._config.get("app", "backdrop", default="mica")
        )
        self._animations = bool(
            self._config.get("app", "animations", default=True)
        )
        self._pill_action = str(
            self._config.get("app", "pill_action", default="plugin")
        )
        apply_theme_colors(theme, accent)
        # Keep WA_TranslucentBackground enabled once for the lifetime of the
        # window so switching backdrop modes never recreates/glitches the
        # native surface. paintEvent fills the rounded rect with >=1 alpha so
        # no interior pixel is click-through.
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setStyleSheet(
            build_stylesheet(self._opacity, self._animations, self._backdrop)
        )
        self.setObjectName("Root")

        self._build_shell()
        self._restore_geometry()
        QTimer.singleShot(0, self._apply_backdrop)

    def contextMenuEvent(self, event: QContextMenuEvent) -> None:
        m = QMenu(self)
        m.addAction("Collapse" if self._expanded else "Expand", self._toggle_expanded)
        m.addSeparator()
        m.addAction("Settings", self.open_settings)
        pills_menu = m.addMenu("Pills")
        self._add_pill_actions(pills_menu)
        m.addSeparator()
        m.addAction("Quit", self.close)
        m.exec(event.globalPos())

    def _build_shell(self) -> None:
        self._header = Header()
        self._header.chevron.clicked.connect(self._toggle_expanded)
        self._header.pill_bar_context_menu_requested.connect(self._show_pill_menu)

        self._tiles_host = QWidget()
        self._tiles_layout = QVBoxLayout(self._tiles_host)
        self._tiles_layout.setContentsMargins(6, 0, 6, 6)
        self._tiles_layout.setSpacing(TILE_GAP)

        self._tiles_scroll = QScrollArea()
        self._tiles_scroll.setWidget(self._tiles_host)
        self._tiles_scroll.setWidgetResizable(True)
        self._tiles_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self._tiles_scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        self._tiles_scroll.setObjectName("TileScroll")
        self._tiles_scroll.setStyleSheet("QScrollArea, QWidget { background: transparent; }")
        self._tiles_scroll.verticalScrollBar().setSingleStep(30)
        self._tiles_scroll.setVisible(False)

        self._stack = QStackedWidget()
        self._stack.addWidget(self._tiles_scroll)
        # Hidden while collapsed; shown (with tiles or settings) on expand so
        # the stack container never overlays the collapsed bar.
        self._stack.setVisible(False)

        self._footer = QWidget()
        footer = QHBoxLayout(self._footer)
        footer.setContentsMargins(8, 0, 5, 2)
        self._settings_button = ActionButton("settings", "Settings", self)
        self._settings_button.clicked.connect(self.open_settings)
        footer.addWidget(self._settings_button)
        footer.addStretch(1)
        self._size_grip = ResizeHandle(self._footer)
        footer.addWidget(self._size_grip)
        self._footer.setFixedHeight(32)
        self._footer.setVisible(False)

        self._root_layout = QVBoxLayout(self)
        self._root_layout.setContentsMargins(0, 0, 0, 0)
        self._root_layout.setSpacing(0)
        self._root_layout.addWidget(self._header)
        self._root_layout.addWidget(self._stack)
        self._root_layout.addWidget(self._footer)

        self._anim = QPropertyAnimation(self, b"geometry")
        self._anim.setDuration(180)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        self._anim.finished.connect(self._finish_resize_animation)

    def register_plugin(self, plugin_cls: type[Plugin]) -> None:
        try:
            ctx = PluginContext(
                config=self._config.scoped(plugin_cls.id),
                window=self,
            )
            plugin = plugin_cls(ctx)
        except Exception:
            log.exception("plugin %s failed to construct", plugin_cls.id)
            return

        try:
            tile = plugin.create_tile()
        except Exception:
            log.exception("plugin %s create_tile failed", plugin_cls.id)
            try:
                plugin.dispose()
            except Exception:
                pass
            return

        self._plugins.append(plugin)
        self._tiles.append(tile)
        self._plugin_tiles[plugin.id] = tile
        self._tiles_layout.addWidget(tile)

        pill = self._header.add_pill()
        self._pills[plugin.id] = pill
        pill.clicked.connect(lambda _checked=False, p=plugin: self._on_pill_click(p))
        pill.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        pill.customContextMenuRequested.connect(
            lambda _pos, p=plugin: self._on_pill_menu(p)
        )
        tile.context_menu_requested.connect(
            lambda _pos, p=plugin: self._on_pill_menu(p)
        )
        plugin.header_changed.connect(self._refresh_pills)

    def finish_setup(self) -> None:
        self._refresh_pills()
        if not self._plugins:
            log.warning("no plugins loaded")
        else:
            start_expanded = self._config.get(
                "app", "start_expanded", default=None
            )
            if start_expanded is None:
                start_expanded = self._config.get("window", "expanded", default=False)
            if start_expanded:
                self._expand(animated=False)

    def _refresh_pills(self) -> None:
        subtext = ""
        subtext_value = ""
        subtext_control = None
        currency_text = ""
        currency_value = ""
        network_rates: tuple[str, str] | None = None
        temperature = None
        for plugin in self._plugins:
            pill = self._pills.get(plugin.id)
            if pill is None:
                continue
            label, status = plugin.header_text()
            pill.update_state(label, status)
            pill.set_controls(plugin.header_controls())
            pill.setVisible(bool(label) and self._pill_enabled(plugin.id))
            if not subtext:
                subtext = plugin.header_subtext()
                if subtext:
                    subtext_value = plugin.header_subtext_value()
                    subtext_control = plugin.header_subtext_control()
            current_currency = plugin.header_currency()
            if current_currency:
                currency_text = current_currency
                currency_value = plugin.header_currency_value()
            rates = plugin.header_network_rates()
            if rates is not None:
                network_rates = rates
            current_temperature = plugin.header_gpu_temperature()
            if current_temperature is not None:
                temperature = current_temperature
        self._header.set_ip(subtext, subtext_value)
        self._header.set_ip_control(subtext_control)
        self._header.set_temperature(temperature)
        self._header.set_network_rates(network_rates)
        self._header.set_currency(currency_text, currency_value)

    def _set_pill_enabled(self, plugin_id: str, enabled: bool) -> None:
        self._config.set(bool(enabled), "window", "pills", plugin_id)
        pill = self._pills.get(plugin_id)
        if pill is not None:
            pill.setVisible(bool(pill.text()) and enabled)

    def _pill_enabled(self, plugin_id: str) -> bool:
        return self._config.get("window", "pills", plugin_id, default=False) is True

    def _add_pill_actions(self, menu: QMenu) -> None:
        for plugin in self._plugins:
            action = menu.addAction(f"Show {plugin.name} pill")
            action.setCheckable(True)
            action.setChecked(self._pill_enabled(plugin.id))
            action.toggled.connect(
                lambda enabled, plugin_id=plugin.id: self._set_pill_enabled(
                    plugin_id, enabled
                )
            )
        menu.setEnabled(bool(self._plugins))

    def _show_pill_menu(self, global_pos) -> None:
        menu = QMenu(self)
        self._add_pill_actions(menu)
        menu.exec(global_pos)

    def _show_only_plugin(self, plugin_id: str | None) -> None:
        self._active_plugin_id = plugin_id
        for pid, tile in self._plugin_tiles.items():
            tile.setVisible(plugin_id is None or pid == plugin_id)

    def _settings_open(self) -> bool:
        return (
            self._settings_panel is not None
            and self._stack.currentWidget() is self._settings_panel
        )

    def _on_pill_click(self, plugin: Plugin) -> None:
        # A pill always leaves Settings for that plugin, never toggles it shut.
        left_settings = self._settings_open()
        if left_settings:
            self._settings_panel.closed.emit()
        if self._pill_action == "all":
            self._show_only_plugin(None)
            self._expand(animated=True, force_resize=True)
            return
        if not left_settings and self._expanded and self._active_plugin_id == plugin.id:
            self._collapse(animated=True)
            return
        self._show_only_plugin(plugin.id)
        self._expand(animated=True, force_resize=True)

    def _on_pill_menu(self, plugin: Plugin) -> None:
        if plugin.on_pill_context():
            return
        menu = plugin.menu()
        if menu is not None:
            menu.exec(self.cursor().pos())

    def _toggle_expanded(self) -> None:
        if self._expanded:
            self._collapse(animated=True)
        else:
            self._show_only_plugin(None)
            self._expand(animated=True)

    def open_settings(self) -> None:
        if self._settings_open():
            self._settings_panel.closed.emit()
            return
        if not self._expanded:
            self._show_only_plugin(None)
            self._expand(animated=False)
        if self._settings_panel is None:
            self._settings_panel = SettingsPanel(
                self, self._config, self._plugins, self
            )
            self._settings_panel.closed.connect(self._close_settings)
            self._stack.addWidget(self._settings_panel)
        self._stack.show()
        self._footer.show()
        self._stack.setCurrentWidget(self._settings_panel)
        self._settings_button.setToolTip("Back to dock")

    def _close_settings(self) -> None:
        if self._expanded:
            self._show_tiles_view()
        else:
            self._show_collapsed_view()
        self._settings_button.setToolTip("Settings")
        self._config.flush()

    def apply_theme(
        self,
        theme: str | None = None,
        accent: str | None = None,
        opacity: float | None = None,
        backdrop: str | None = None,
    ) -> None:
        theme = str(
            theme or self._config.get("app", "theme", default="dark")
        )
        accent = str(
            accent or self._config.get("app", "accent", default="blue")
        )
        self._opacity = float(
            opacity
            if opacity is not None
            else self._config.get("app", "opacity", default=0.86)
        )
        self._backdrop = str(
            backdrop or self._config.get("app", "backdrop", default="mica")
        )
        apply_theme_colors(theme, accent)
        self.setStyleSheet(
            build_stylesheet(self._opacity, self._animations, self._backdrop)
        )
        self._apply_backdrop()
        self._retheme_all()
        self.update()

    def _retheme_all(self) -> None:
        self._header.retheme()
        self._settings_button.set_icon(
            self._settings_button._icon_name, Colors.TEXT_SECONDARY
        )
        for tile in self._tiles:
            tile.retheme()
        for plugin in self._plugins:
            retheme = getattr(plugin, "retheme", None)
            if retheme is not None:
                retheme()

    def set_animations_enabled(self, enabled: bool) -> None:
        self._animations = bool(enabled)
        if not self._animations:
            self._anim.stop()

    def set_always_on_top(self, enabled: bool) -> None:
        flags = self.windowFlags()
        if enabled:
            flags |= Qt.WindowType.WindowStaysOnTopHint
        else:
            flags &= ~Qt.WindowType.WindowStaysOnTopHint
        self.setWindowFlags(flags)
        self.show()

    def set_pill_action(self, action: str) -> None:
        self._pill_action = action

    def _show_tiles_view(self) -> None:
        self._stack.show()
        self._tiles_scroll.show()
        self._stack.setCurrentWidget(self._tiles_scroll)
        self._footer.show()

    def _show_collapsed_view(self) -> None:
        self._stack.hide()
        self._footer.hide()

    def _expand(self, animated: bool = True, force_resize: bool = False) -> None:
        if self._expanded and not force_resize:
            return
        self._expanded = True
        self._header.set_chevron("chevron-up", 15)
        self._header.chevron.setToolTip("Collapse dock")
        self._header.chevron.setAccessibleName("Collapse dock")
        self._show_tiles_view()

        visible_tiles = [t for t in self._tiles if not t.isHidden()]
        content_h = (
            COLLAPSED_HEIGHT
            + sum(t.height() for t in visible_tiles)
            + max(0, len(visible_tiles) - 1) * TILE_GAP
            + 6
            + self._footer.height()
        )
        area = self._screen_work_area()
        # Measure from the header's resting position, not the current top edge:
        # an upward-expanded (or still animating) window's top is elsewhere.
        anchor_y = self._anchor_y()
        # The previous view's minimum height must not clamp a smaller one.
        self.setMinimumHeight(COLLAPSED_HEIGHT)
        if self._active_plugin_id is not None:
            desired = max(120, content_h)
        else:
            desired = max(MIN_EXPANDED_HEIGHT, self._expanded_height or content_h)
        space_below = area.bottom() - anchor_y + 1
        space_above = anchor_y + COLLAPSED_HEIGHT - area.top()

        if space_below < desired and space_above > space_below:
            self._expanded_upward = True
            self._set_layout_order(upward=True)
            target = min(desired, max(COLLAPSED_HEIGHT, space_above))
            target_y = anchor_y + COLLAPSED_HEIGHT - target
        else:
            self._expanded_upward = False
            self._set_layout_order(upward=False)
            target = min(desired, max(COLLAPSED_HEIGHT, space_below))
            target_y = anchor_y

        if self._active_plugin_id is None:
            self._expanded_height = target
        self._animate_height(target, animated, target_y=target_y)

    def _collapse(self, animated: bool = True) -> None:
        if not self._expanded:
            return
        target_y = self._anchor_y()
        self._expanded = False
        self.setMinimumHeight(COLLAPSED_HEIGHT)
        self._header.set_chevron("chevron-down", 15)
        self._header.chevron.setToolTip("Expand dock")
        self._header.chevron.setAccessibleName("Expand dock")
        self._size_grip.setVisible(False)
        self._show_collapsed_view()
        if self._expanded_upward:
            # Switch the layout back to downward so the header (pills) sits at
            # the top of the collapsed bar instead of being pushed below it.
            self._expanded_upward = False
            self._set_layout_order(upward=False)
        self._animate_height(COLLAPSED_HEIGHT, animated, target_y=target_y)

    def _anchor_y(self) -> int:
        """Top of the collapsed bar, wherever the window is headed."""
        rect = self.geometry()
        if self._anim.state() == QPropertyAnimation.State.Running:
            rect = self._anim.endValue()
        if self._expanded_upward:
            return rect.y() + rect.height() - COLLAPSED_HEIGHT
        return rect.y()

    def _set_layout_order(self, upward: bool) -> None:
        for w in (self._header, self._stack, self._footer):
            self._root_layout.removeWidget(w)
        order = (
            (self._footer, self._stack, self._header)
            if upward
            else (self._header, self._stack, self._footer)
        )
        for w in order:
            self._root_layout.addWidget(w)
        self._tiles_layout.setContentsMargins(6, 6, 6, 0) if upward else self._tiles_layout.setContentsMargins(6, 0, 6, 6)
        self._size_grip.set_upward(upward)

    def _animate_height(self, target_height: int, animated: bool, target_y: int | None = None) -> None:
        self._anim.stop()
        y = self.y() if target_y is None else target_y
        target = QRect(self.x(), y, self.width(), target_height)
        if not animated or not self._animations:
            self.setGeometry(target)
            self._finish_resize_animation()
            return
        self._anim.setStartValue(self.geometry())
        self._anim.setEndValue(target)
        self._anim.start()

    def _finish_resize_animation(self) -> None:
        if self._expanded:
            self.setMinimumHeight(min(MIN_EXPANDED_HEIGHT, self.height()))
            self._size_grip.setVisible(True)

    def _restore_geometry(self) -> None:
        geom = self._config.get("window", "geometry", default=None)
        if isinstance(geom, list) and len(geom) == 4:
            try:
                x, y, w, h = (int(value) for value in geom)
            except (TypeError, ValueError, OverflowError):
                self._place_default()
                return
            self.move(x, y)
            self.resize(max(MIN_WIDTH, min(MAX_WIDTH, w)), COLLAPSED_HEIGHT)
            if h >= MIN_EXPANDED_HEIGHT:
                self._expanded_height = h
            if QGuiApplication.screenAt(self.frameGeometry().center()) is None:
                self._place_default()
            return
        self._place_default()

    def _place_default(self) -> None:
        screen = QGuiApplication.primaryScreen()
        if screen is None:
            return
        area = screen.availableGeometry()
        self.move(area.left() + 40, area.top() + 40)
        self.resize(DEFAULT_WIDTH, COLLAPSED_HEIGHT)

    def _screen_work_area(self):
        screen = QGuiApplication.screenAt(self.frameGeometry().center())
        if screen is None:
            screen = QGuiApplication.primaryScreen()
        return screen.availableGeometry()

    def moveEvent(self, event) -> None:
        super().moveEvent(event)
        self._save_geometry()

    def resizeEvent(self, event) -> None:
        super().resizeEvent(event)
        if not self._expanded:
            return
        # Pill plugin height is not the dock's last expand height.
        if self._active_plugin_id is None:
            self._expanded_height = self.height()
        self._save_geometry()

    def _save_geometry(self) -> None:
        height = self._expanded_height or DEFAULT_EXPANDED_HEIGHT
        self._config.set(
            [self.x(), self._anchor_y(), self.width(), height],
            "window",
            "geometry",
        )

    def closeEvent(self, event) -> None:
        self._save_geometry()
        self._config.set(self._expanded, "window", "expanded")
        self._config.flush()
        for plugin in self._plugins:
            try:
                plugin.dispose()
            except Exception:
                log.exception("dispose failed for %s", plugin.id)
        super().closeEvent(event)
        QApplication.quit()

    def paintEvent(self, event) -> None:
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = self.rect().adjusted(0, 0, -1, -1)
        path = QPainterPath()
        path.addRoundedRect(rect, 8.0, 8.0)

        bg = QColor(Colors.BG)
        if self._backdrop == "none":
            alpha = 1.0
        elif self._backdrop == "solid":
            alpha = max(0.35, min(1.0, self._opacity))
        elif self._backdrop == "hyperglass":
            t = max(0.0, min(1.0, (self._opacity - 0.65) / 0.35))
            alpha = 0.04 + t * 0.42
        else:
            alpha = max(0.28, min(0.90, self._opacity * 0.62))
        bg.setAlphaF(alpha)

        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(bg)
        painter.drawPath(path)

        border = QColor(255, 255, 255, 24) if Colors.BG.lower() != "#eef1f6" else QColor(15, 23, 42, 24)
        painter.setPen(border)
        painter.setBrush(Qt.BrushStyle.NoBrush)
        painter.drawPath(path)
        painter.end()

    def _apply_backdrop(self) -> None:
        if self._backdrop == "hyperglass":
            t = max(0.0, min(1.0, (self._opacity - 0.65) / 0.35))
            tint_alpha = 0.06 + t * 0.44
        else:
            tint_alpha = max(0.18, min(1.0, self._opacity * 0.65))
        tint = bg_with_alpha(Colors.BG, tint_alpha)
        style = apply_backdrop(self, style=self._backdrop, acrylic_tint=tint)
        log.debug("backdrop=%s", style)
