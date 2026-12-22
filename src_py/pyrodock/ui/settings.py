from __future__ import annotations

import json
import math
from typing import Callable

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QDoubleSpinBox,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from ..core.plugin import Plugin, SettingField
from .theme import (
    ACCENT_CHOICES,
    BACKDROP_CHOICES,
    THEME_CHOICES,
    Colors,
    apply_theme_colors,
    build_stylesheet,
)
from .widgets import NoWheelComboBox, ToggleSwitch, get_icon


def _default_for(field: SettingField) -> object:
    if field.default is not None:
        return field.default
    if field.kind == "toggle":
        return False
    if field.kind == "combo":
        return field.choices[0][0] if field.choices else ""
    if field.kind in ("int", "float"):
        return field.minimum
    return ""


class SettingRow(QWidget):
    changed = Signal(str, object, bool)

    def __init__(
        self,
        field: SettingField,
        value: object,
        on_change: Callable[[str, object, bool], None],
        parent: QWidget | None = None,
    ):
        super().__init__(parent)
        self._field = field
        self._on_change = on_change
        self._widget: QWidget | None = None
        self._visible = True

        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(14)

        text_col = QWidget()
        text_layout = QVBoxLayout(text_col)
        text_layout.setContentsMargins(0, 0, 0, 0)
        text_layout.setSpacing(1)
        label = QLabel(field.label)
        label.setObjectName("SettingLabel")
        text_layout.addWidget(label)
        if field.description:
            description = QLabel(field.description)
            description.setObjectName("SettingDescription")
            description.setWordWrap(True)
            text_layout.addWidget(description)
        layout.addWidget(text_col, 1)

        self._widget = self._build_widget(value)
        layout.addWidget(
            self._widget, 0, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter
        )
        self.changed.connect(self._on_change)

    def _emit(self, value: object, immediate: bool) -> None:
        self.changed.emit(self._field.key, value, immediate)

    def _build_widget(self, value: object) -> QWidget:
        kind = self._field.kind
        if kind == "toggle":
            widget = ToggleSwitch(bool(value))
            widget.toggled.connect(lambda checked: self._emit(checked, True))
            return widget

        if kind == "combo":
            widget = NoWheelComboBox()
            for choice_value, label in self._field.choices:
                widget.addItem(label, choice_value)
            index = widget.findData(value)
            widget.setCurrentIndex(index if index >= 0 else 0)
            widget.currentIndexChanged.connect(
                lambda _index: self._emit(widget.currentData(), True)
            )
            return widget

        if kind in ("int", "float"):
            if kind == "int":
                widget = NoWheelSpinBox()
                widget.setRange(int(self._field.minimum), int(self._field.maximum))
                widget.setSingleStep(int(self._field.step))
                widget.setValue(int(value))
            else:
                widget = NoWheelDoubleSpinBox()
                widget.setRange(float(self._field.minimum), float(self._field.maximum))
                widget.setSingleStep(float(self._field.step))
                decimals = max(0, -math.floor(math.log10(float(self._field.step))))
                widget.setDecimals(min(6, decimals))
                widget.setValue(float(value))
            widget.valueChanged.connect(
                lambda _value: self._emit(widget.value(), True)
            )
            return widget

        if kind == "opacity":
            container = QWidget()
            layout = QHBoxLayout(container)
            layout.setContentsMargins(0, 0, 0, 0)
            layout.setSpacing(8)
            slider = QSlider(Qt.Orientation.Horizontal)
            slider.setRange(65, 100)
            slider.setValue(int(round(float(value) * 100)))
            slider.setFixedWidth(140)
            value_label = QLabel(f"{slider.value()}%")
            value_label.setFixedWidth(38)
            value_label.setAlignment(
                Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter
            )
            slider.valueChanged.connect(
                lambda v: (
                    value_label.setText(f"{v}%"),
                    self._emit(v / 100.0, True),
                )
            )
            layout.addWidget(slider, 1)
            layout.addWidget(value_label)
            self._opacity_slider = slider
            self._opacity_label = value_label
            return container

        widget = QLineEdit()
        widget.setPlaceholderText(self._field.placeholder)
        if kind == "password":
            widget.setEchoMode(QLineEdit.EchoMode.Password)
        widget.setText("" if value is None else str(value))
        widget.textEdited.connect(lambda text: self._emit(text, False))
        widget.editingFinished.connect(lambda: self._emit(widget.text(), True))
        return widget

    def value(self) -> object:
        kind = self._field.kind
        if kind == "toggle":
            return self._widget.isChecked()
        if kind == "combo":
            return self._widget.currentData()
        if kind in ("int", "float"):
            return self._widget.value()
        if kind == "opacity":
            return self._opacity_slider.value() / 100.0
        return self._widget.text()

    def set_value(self, value: object) -> None:
        kind = self._field.kind
        widget = self._widget
        if kind == "toggle":
            widget.blockSignals(True)
            widget.setChecked(bool(value))
            widget.blockSignals(False)
        elif kind == "combo":
            widget.blockSignals(True)
            index = widget.findData(value)
            widget.setCurrentIndex(index if index >= 0 else 0)
            widget.blockSignals(False)
        elif kind in ("int", "float"):
            widget.blockSignals(True)
            widget.setValue(value)
            widget.blockSignals(False)
        elif kind == "opacity":
            widget.blockSignals(True)
            widget.setValue(int(round(float(value) * 100)))
            widget.blockSignals(False)
        else:
            widget.blockSignals(True)
            widget.setText("" if value is None else str(value))
            widget.blockSignals(False)

    def set_visible(self, visible: bool) -> None:
        self._visible = visible
        self.setVisible(visible)

    def is_visible(self) -> bool:
        return self._visible

    def matches_query(self, query: str) -> bool:
        if not query:
            return True
        q = query.strip().lower()
        haystack = " ".join(
            [
                self._field.key,
                self._field.label,
                self._field.description,
            ]
        ).lower()
        return q in haystack


class NoWheelSpinBox(QSpinBox):
    def wheelEvent(self, event) -> None:
        event.ignore()


class NoWheelDoubleSpinBox(QDoubleSpinBox):
    def wheelEvent(self, event) -> None:
        event.ignore()


class SettingsPanel(QWidget):
    """Settings UI integrated into the dock (no separate dialog).

    Emits ``closed`` when the user taps back / close so the dock can
    switch back to the tiles view.
    """

    closed = Signal()

    def __init__(
        self,
        window: QWidget,
        config,
        plugins: list[Plugin],
        parent: QWidget | None = None,
    ):
        super().__init__(parent)
        self._window = window
        self._config = config
        self._plugins = plugins
        self.setObjectName("SettingsPanel")
        self._plugin_rows: list[SettingRow] = []
        self._current_plugin: Plugin | None = None
        self._tab_buttons: dict[str, QPushButton] = {}
        self._all_rows: list[SettingRow] = []
        self._search_edit: QLineEdit | None = None

        theme, accent, opacity, animations, backdrop = self._read_theme_settings()
        apply_theme_colors(theme, accent)
        self.setStyleSheet(
            build_stylesheet(opacity, animations, backdrop)
        )
        self.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, True)

        self._build()
        self._select_plugin(0)

    def _read_theme_settings(self) -> tuple[str, str, float, bool, str]:
        theme = str(self._config.get("app", "theme", default="dark"))
        accent = str(self._config.get("app", "accent", default="blue"))
        opacity = float(self._config.get("app", "opacity", default=0.86))
        animations = bool(
            self._config.get("app", "animations", default=True)
        )
        backdrop = str(
            self._config.get("app", "backdrop", default="mica")
        )
        return theme, accent, opacity, animations, backdrop

    def _build(self) -> None:
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)

        # Header with back button
        header = QWidget()
        header.setFixedHeight(50)
        header_layout = QHBoxLayout(header)
        header_layout.setContentsMargins(8, 4, 8, 4)
        header_layout.setSpacing(6)

        back = QPushButton()
        back.setObjectName("IconButton")
        back.setFixedSize(24, 24)
        back.setIcon(get_icon("chevron-left", Colors.TEXT_SECONDARY, 14))
        back.setToolTip("Back to dock")
        back.clicked.connect(self.closed.emit)
        header_layout.addWidget(back)

        mark = QFrame()
        mark.setObjectName("LogoMark")
        mark.setFixedSize(34, 34)
        letter = QLabel("P", mark)
        letter.setObjectName("LogoLetter")
        letter.setAlignment(Qt.AlignmentFlag.AlignCenter)
        mark_layout = QVBoxLayout(mark)
        mark_layout.setContentsMargins(0, 0, 0, 0)
        mark_layout.addWidget(letter)
        header_layout.addWidget(mark)

        text_col = QWidget()
        text_layout = QVBoxLayout(text_col)
        text_layout.setContentsMargins(0, 0, 0, 0)
        text_layout.setSpacing(1)
        title = QLabel("Settings")
        title.setObjectName("PageTitle")
        subtitle = QLabel("Appearance, plugins, and behavior")
        subtitle.setObjectName("PageSubtitle")
        text_layout.addWidget(title)
        text_layout.addWidget(subtitle)
        header_layout.addWidget(text_col, 1)
        header_layout.addStretch(1)

        root.addWidget(header)
        root.addWidget(self._divider())

        # Search bar
        search_bar = QWidget()
        search_layout = QHBoxLayout(search_bar)
        search_layout.setContentsMargins(16, 8, 16, 8)
        search_layout.setSpacing(8)
        search_icon = QLabel()
        search_icon.setPixmap(get_icon("search", Colors.TEXT_SECONDARY, 13).pixmap(13, 13))
        search_layout.addWidget(search_icon)
        self._search_edit = QLineEdit()
        self._search_edit.setPlaceholderText("Search settings…")
        self._search_edit.setFixedHeight(26)
        self._search_edit.textChanged.connect(self._filter_settings)
        search_layout.addWidget(self._search_edit, 1)
        root.addWidget(search_bar)
        root.addWidget(self._divider())

        tabs = QWidget()
        tabs_layout = QHBoxLayout(tabs)
        tabs_layout.setContentsMargins(16, 0, 16, 8)
        tabs_layout.setSpacing(6)
        for key, label in (
            ("general", "General"),
            ("appearance", "Appearance"),
            ("plugins", "Plugins"),
        ):
            button = QPushButton(label)
            button.setObjectName("SettingsTab")
            button.setProperty("active", key == "general")
            button.clicked.connect(lambda _checked=False, k=key: self._show_page(k))
            self._tab_buttons[key] = button
            tabs_layout.addWidget(button)
        tabs_layout.addStretch(1)
        root.addWidget(tabs)

        self._stack = QStackedWidget()
        self._stack.addWidget(self._build_general_page())
        self._stack.addWidget(self._build_appearance_page())
        self._stack.addWidget(self._build_plugins_page())
        root.addWidget(self._stack, 1)

        footer = QWidget()
        footer_layout = QHBoxLayout(footer)
        footer_layout.setContentsMargins(16, 0, 16, 14)
        footer_layout.setSpacing(8)
        hint = QLabel("Changes save automatically")
        hint.setObjectName("FooterHint")
        footer_layout.addWidget(hint)
        footer_layout.addStretch(1)
        export_btn = QPushButton("Export config…")
        export_btn.setObjectName("Ghost")
        export_btn.setFixedHeight(26)
        export_btn.clicked.connect(self._export_config)
        footer_layout.addWidget(export_btn)
        import_btn = QPushButton("Import config…")
        import_btn.setObjectName("Ghost")
        import_btn.setFixedHeight(26)
        import_btn.clicked.connect(self._import_config)
        footer_layout.addWidget(import_btn)
        reset_btn = QPushButton("Reset all to defaults")
        reset_btn.setObjectName("Ghost")
        reset_btn.setFixedHeight(26)
        reset_btn.clicked.connect(self._reset_all)
        footer_layout.addWidget(reset_btn)
        root.addWidget(footer)

    def _divider(self) -> QFrame:
        divider = QFrame()
        divider.setObjectName("Divider")
        divider.setFixedHeight(1)
        return divider

    def _show_page(self, key: str) -> None:
        indices = {"general": 0, "appearance": 1, "plugins": 2}
        self._stack.setCurrentIndex(indices.get(key, 0))
        for tab_key, button in self._tab_buttons.items():
            button.setProperty("active", tab_key == key)
            button.style().unpolish(button)
            button.style().polish(button)

    def _page_header(self, title: str, subtitle: str) -> QWidget:
        wrapper = QWidget()
        layout = QVBoxLayout(wrapper)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(2)
        title_label = QLabel(title)
        title_label.setObjectName("PageTitle")
        text_label = QLabel(subtitle)
        text_label.setObjectName("PageSubtitle")
        text_label.setWordWrap(True)
        layout.addWidget(title_label)
        layout.addWidget(text_label)
        return wrapper

    def _card(self) -> tuple[QFrame, QVBoxLayout]:
        card = QFrame()
        card.setObjectName("Card")
        layout = QVBoxLayout(card)
        layout.setContentsMargins(14, 12, 14, 14)
        layout.setSpacing(12)
        return card, layout

    def _add_row(
        self,
        layout: QVBoxLayout,
        field: SettingField,
        value: object,
        callback: Callable[[str, object, bool], None],
    ) -> SettingRow:
        row = SettingRow(field, value, callback)
        layout.addWidget(row)
        self._all_rows.append(row)
        return row

    def _filter_settings(self, query: str) -> None:
        for row in self._all_rows:
            row.set_visible(row.matches_query(query))

    def _wrap_scroll(self, content: QWidget) -> QScrollArea:
        scroll = QScrollArea()
        scroll.setObjectName("SettingsScroll")
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        content.setObjectName("SettingsContent")
        scroll.setWidget(content)
        return scroll

    def _build_general_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(16, 12, 16, 16)
        layout.setSpacing(12)
        layout.addWidget(self._page_header(
            "Behavior",
            "Control how the dock opens, collapses, and stays on top.",
        ))
        card, card_layout = self._card()

        def apply(key: str, value: object, immediate: bool) -> None:
            if immediate:
                self._apply_global(key, value)

        self._add_row(
            card_layout,
            SettingField(
                "animations",
                "Animated transitions",
                "toggle",
                "Animate expand, collapse, and resize.",
                default=True,
            ),
            bool(self._config.get("app", "animations", default=True)),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "always_on_top",
                "Always on top",
                "toggle",
                "Keep the dock above other windows.",
                default=True,
            ),
            bool(self._config.get("app", "always_on_top", default=True)),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "pill_action",
                "Pill click action",
                "combo",
                "What clicking a plugin pill does.",
                choices=(
                    ("plugin", "Show that plugin"),
                    ("all", "Show all tiles"),
                ),
                default="plugin",
            ),
            str(self._config.get("app", "pill_action", default="plugin")),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "start_expanded",
                "Start expanded",
                "toggle",
                "Open the dock expanded on startup.",
                default=False,
            ),
            bool(self._config.get("app", "start_expanded", default=False)),
            apply,
        )

        card_layout.addStretch(1)
        layout.addWidget(card)
        layout.addStretch(1)
        return self._wrap_scroll(page)

    def _build_appearance_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(16, 12, 16, 16)
        layout.setSpacing(12)
        layout.addWidget(self._page_header(
            "Appearance",
            "Choose a theme, backdrop, accent color, and dock opacity.",
        ))
        card, card_layout = self._card()

        def apply(key: str, value: object, immediate: bool) -> None:
            if immediate:
                self._apply_global(key, value)

        self._add_row(
            card_layout,
            SettingField(
                "theme",
                "Theme",
                "combo",
                "Color scheme for the dock.",
                choices=THEME_CHOICES,
                default="dark",
            ),
            str(self._config.get("app", "theme", default="dark")),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "backdrop",
                "Backdrop",
                "combo",
                "Window background style (glass effects).",
                choices=BACKDROP_CHOICES,
                default="mica",
            ),
            str(self._config.get("app", "backdrop", default="mica")),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "accent",
                "Accent color",
                "combo",
                "Primary accent used by controls and charts.",
                choices=ACCENT_CHOICES,
                default="blue",
            ),
            str(self._config.get("app", "accent", default="blue")),
            apply,
        )
        self._add_row(
            card_layout,
            SettingField(
                "opacity",
                "Dock opacity",
                "opacity",
                "Transparency of the dock backdrop.",
                default=0.86,
            ),
            float(self._config.get("app", "opacity", default=0.86)),
            apply,
        )

        card_layout.addStretch(1)
        layout.addWidget(card)
        layout.addStretch(1)
        return self._wrap_scroll(page)

    def _build_plugins_page(self) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(16, 12, 16, 16)
        layout.setSpacing(12)
        layout.addWidget(self._page_header(
            "Plugins",
            "Configure individual plugins. Changes apply immediately.",
        ))

        body = QHBoxLayout()
        body.setSpacing(12)

        left = QWidget()
        left.setFixedWidth(168)
        left_layout = QVBoxLayout(left)
        left_layout.setContentsMargins(0, 0, 0, 0)
        self._plugin_list = QListWidget()
        self._plugin_list.setObjectName("PluginList")
        self._plugin_list.currentRowChanged.connect(self._select_plugin)
        for plugin in self._plugins:
            self._plugin_list.addItem(plugin.name)
        left_layout.addWidget(self._plugin_list)
        body.addWidget(left, 0)

        scroll = QScrollArea()
        scroll.setObjectName("SettingsScroll")
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        content = QWidget()
        content.setObjectName("SettingsContent")
        content_layout = QVBoxLayout(content)
        content_layout.setContentsMargins(0, 0, 0, 0)
        content_layout.setSpacing(10)
        scroll.setWidget(content)
        body.addWidget(scroll, 1)
        layout.addLayout(body, 1)
        self._content_layout = content_layout
        return page

    def _select_plugin(self, row: int) -> None:
        if row < 0 or row >= len(self._plugins):
            self._current_plugin = None
        else:
            self._current_plugin = self._plugins[row]
        self._rebuild_plugin_content()

    def _rebuild_plugin_content(self) -> None:
        layout = self._content_layout
        while layout.count():
            item = layout.takeAt(0)
            widget = item.widget()
            if widget is not None:
                widget.deleteLater()

        self._plugin_rows = []
        plugin = self._current_plugin
        if plugin is None:
            empty = QLabel("No plugins loaded.")
            empty.setObjectName("MutedLabel")
            layout.addWidget(empty)
            return

        layout.addWidget(self._page_header(plugin.name, f"Plugin settings · {plugin.id}"))
        fields = plugin.settings_fields()
        if not fields:
            empty = QLabel("This plugin does not expose any settings.")
            empty.setObjectName("MutedLabel")
            empty.setWordWrap(True)
            layout.addWidget(empty)
            layout.addStretch(1)
            return

        for field in fields:
            value = plugin.ctx.config.get(field.key, default=_default_for(field))
            row = SettingRow(field, value, self._on_plugin_changed)
            self._plugin_rows.append(row)
            layout.addWidget(row)

        reset = QPushButton("Reset to defaults")
        reset.setObjectName("Ghost")
        reset.clicked.connect(lambda: self._reset_plugin(plugin))
        row = QWidget()
        row_layout = QHBoxLayout(row)
        row_layout.setContentsMargins(0, 0, 0, 0)
        row_layout.addStretch(1)
        row_layout.addWidget(reset)
        layout.addWidget(row)
        layout.addStretch(1)

    def _on_plugin_changed(
        self, key: str, value: object, immediate: bool
    ) -> None:
        if not immediate or self._current_plugin is None:
            return
        values = {
            row._field.key: row.value()
            for row in self._plugin_rows
        }
        self._current_plugin.apply_settings(values)
        self._config.save()

    def _reset_plugin(self, plugin: Plugin) -> None:
        for row in self._plugin_rows:
            row.set_value(_default_for(row._field))
        values = {row._field.key: row.value() for row in self._plugin_rows}
        plugin.apply_settings(values)
        self._config.save()

    def _apply_global(self, key: str, value: object) -> None:
        self._config.set_app(key, value)
        theme = str(self._config.get("app", "theme", default="dark"))
        accent = str(self._config.get("app", "accent", default="blue"))
        opacity = float(self._config.get("app", "opacity", default=0.86))
        animations = bool(
            self._config.get("app", "animations", default=True)
        )
        backdrop = str(
            self._config.get("app", "backdrop", default="mica")
        )
        apply_theme_colors(theme, accent)
        self.setStyleSheet(
            build_stylesheet(opacity, animations, backdrop)
        )
        self._window.apply_theme(theme, accent, opacity, backdrop)
        if key == "animations":
            self._window.set_animations_enabled(bool(value))
        elif key == "always_on_top":
            self._window.set_always_on_top(bool(value))
        elif key == "pill_action":
            self._window.set_pill_action(str(value))
        self._config.save()

    def _make_message_box(
        self,
        icon: QMessageBox.Icon,
        title: str,
        text: str,
        buttons: QMessageBox.StandardButton = QMessageBox.StandardButton.Ok,
        default: QMessageBox.StandardButton = QMessageBox.StandardButton.NoButton,
    ) -> QMessageBox:
        box = QMessageBox(icon, title, text, buttons, self)
        box.setDefaultButton(default)
        box.setWindowFlags(box.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)
        return box

    def _reset_all(self) -> None:
        box = self._make_message_box(
            QMessageBox.Icon.Question,
            "Reset all settings",
            "Reset all global and plugin settings to their defaults?\n"
            "This cannot be undone.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if box.exec() != QMessageBox.StandardButton.Yes:
            return
        defaults = {
            "animations": True,
            "always_on_top": True,
            "pill_action": "plugin",
            "start_expanded": False,
            "theme": "dark",
            "accent": "blue",
            "opacity": 0.86,
            "backdrop": "mica",
        }
        for key, value in defaults.items():
            self._config.set_app(key, value)
        self._config.flush()
        self._refresh_rows()

    def _refresh_rows(self) -> None:
        theme = str(self._config.get("app", "theme", default="dark"))
        accent = str(self._config.get("app", "accent", default="blue"))
        opacity = float(self._config.get("app", "opacity", default=0.86))
        animations = bool(
            self._config.get("app", "animations", default=True)
        )
        backdrop = str(
            self._config.get("app", "backdrop", default="mica")
        )
        apply_theme_colors(theme, accent)
        self.setStyleSheet(
            build_stylesheet(opacity, animations, backdrop)
        )
        self._window.apply_theme(theme, accent, opacity, backdrop)

    def _export_config(self) -> None:
        path, _ = QFileDialog.getSaveFileName(
            self,
            "Export configuration",
            "pyrodock-config.json",
            "JSON files (*.json)",
        )
        if not path:
            return
        try:
            self._config.flush()
            data = json.dumps(self._config._data, indent=2)
            with open(path, "w", encoding="utf-8") as f:
                f.write(data)
        except Exception as exc:
            self._make_message_box(
                QMessageBox.Icon.Warning, "Export failed", str(exc)
            ).exec()

    def _import_config(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Import configuration",
            "",
            "JSON files (*.json)",
        )
        if not path:
            return
        try:
            with open(path, "r", encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("Configuration file must contain a JSON object")
            self._config._data = data
            self._config._dirty = True
            self._config.flush()
            self._refresh_rows()
            self._make_message_box(
                QMessageBox.Icon.Information,
                "Import complete",
                "Configuration imported successfully.",
            ).exec()
        except Exception as exc:
            self._make_message_box(
                QMessageBox.Icon.Warning, "Import failed", str(exc)
            ).exec()
