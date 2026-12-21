from __future__ import annotations

import logging
import queue
import threading
import time
from dataclasses import dataclass
from fractions import Fraction
from typing import Literal

from PySide6.QtCore import QEvent, QObject, Qt, QTimer, Signal
from PySide6.QtWidgets import QHBoxLayout, QLabel, QMenu, QSlider, QVBoxLayout, QWidget

from ...core.plugin import Plugin, PluginContext, SettingField
from ...ui.widgets import NoWheelComboBox, NoWheelSlider, Tile
from .control import (
    BRIGHTNESS_STEP_POINTS,
    DisplayControl,
    MonitorReading,
    cursor_position,
    monitor_indices_at_point,
    monitor_names,
    read_monitor_values,
    scale_monitors,
    set_monitor_value,
)

log = logging.getLogger(__name__)

DisplayActionKind = Literal["discover", "read", "set", "scale"]

HOTKEY_VKS: dict[int, int] = {
    120: -1,
    121: 1,
}
CTRL_VKS = {17, 162, 163}
ALT_VKS = {18, 164, 165}
HOTKEY_COOLDOWN_SEC = 0.08


@dataclass(frozen=True)
class DisplayRequest:
    kind: DisplayActionKind
    monitor_index: int | None = None
    control: DisplayControl | None = None
    value: int | None = None


class DisplayPlugin(Plugin):
    id = "display"
    name = "Display"
    icon = "monitor"
    priority = 25

    _inventory_ready = Signal(object)
    _monitor_updated = Signal(int, object, object, str, str)
    _action_finished = Signal(bool, str)

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._actions: queue.Queue[DisplayRequest | None] = queue.Queue()
        self._scale_ratios: dict[int, Fraction] = {}
        self._brightness_step = int(
            ctx.config.get("brightness_step", default=BRIGHTNESS_STEP_POINTS)
        )
        self._worker = threading.Thread(
            target=self._run_actions, daemon=True, name="display-control"
        )
        self._worker.start()
        self._listener = None
        self._hotkeys_available = False
        self._pressed_vks: set[int] = set()
        self.ctx.window.installEventFilter(self)
        self._last_hotkey_at = 0.0
        self._monitor_combo: NoWheelComboBox | None = None
        self._sliders: dict[DisplayControl, QSlider] = {}
        self._value_labels: dict[DisplayControl, QLabel] = {}
        self._slider_timers: dict[DisplayControl, QTimer] = {}
        self._syncing_controls = False
        self._inventory_ready.connect(self._apply_inventory)
        self._monitor_updated.connect(self._apply_monitor_state)
        self._action_finished.connect(self._show_action_result)

        try:
            from pynput import keyboard

            self._listener = keyboard.Listener(
                on_press=self._on_press,
                on_release=self._on_release,
            )
            self._listener.start()
            self._hotkeys_available = True
        except Exception:
            log.exception("Failed to start display-control hotkeys")

        self._queue_action(DisplayRequest("discover"))

    @staticmethod
    def _extract_vk(key: object) -> int | None:
        vk = getattr(key, "vk", None)
        if vk is None:
            vk = getattr(getattr(key, "value", None), "vk", None)
        return vk if isinstance(vk, int) else None

    def _on_press(self, key: object) -> None:
        vk = self._extract_vk(key)
        if vk is None:
            return

        self._pressed_vks.add(vk)
        direction = HOTKEY_VKS.get(vk)
        if direction is None:
            return

        if (self._pressed_vks & CTRL_VKS) and (self._pressed_vks & ALT_VKS):
            now = time.monotonic()
            if now - self._last_hotkey_at >= HOTKEY_COOLDOWN_SEC:
                self._last_hotkey_at = now
                self._queue_action(DisplayRequest("scale", value=direction))

    def _on_release(self, key: object) -> None:
        vk = self._extract_vk(key)
        if vk is not None:
            self._pressed_vks.discard(vk)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("Display control")
        tile.subtitle(
            f"Ctrl+Alt+F9/F10: brightness ±{self._brightness_step} points; "
            "contrast follows its ratio"
            if self._hotkeys_available
            else "Hotkeys unavailable · install pynput"
        )
        tile.setToolTip(
            "Choose a monitor for manual slider control. The linked hotkeys affect "
            "the monitor under the cursor."
        )

        controls = QWidget()
        layout = QVBoxLayout(controls)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(2)

        monitor_row = QHBoxLayout()
        monitor_row.setContentsMargins(0, 0, 0, 0)
        monitor_row.setSpacing(6)
        monitor_label = QLabel("Monitor")
        monitor_label.setObjectName("TileSubtitle")
        self._monitor_combo = NoWheelComboBox()
        self._monitor_combo.setMinimumContentsLength(12)
        self._monitor_combo.setSizeAdjustPolicy(
            NoWheelComboBox.SizeAdjustPolicy.AdjustToMinimumContentsLengthWithIcon
        )
        self._monitor_combo.setMaximumWidth(300)
        self._monitor_combo.setEnabled(False)
        self._monitor_combo.setAccessibleName("Monitor for manual display controls")
        self._monitor_combo.currentIndexChanged.connect(self._on_monitor_changed)
        monitor_row.addWidget(monitor_label)
        monitor_row.addWidget(self._monitor_combo, 1)
        layout.addLayout(monitor_row)

        self._add_slider_row(layout, "brightness", "Brightness")
        self._add_slider_row(layout, "contrast", "Contrast")
        tile.add_detail_widget(controls)
        tile.action("refresh", "Refresh monitor values", self._refresh_selected)
        self._tile = tile
        return tile

    def header_text(self) -> tuple[str, str]:
        return ("Display", "muted")

    def menu(self) -> QMenu | None:
        menu = QMenu()
        menu.addAction("Refresh monitor values", self._refresh_selected)
        menu.addSeparator()
        menu.addAction(
            "Lower brightness + contrast  ·  Ctrl+Alt+F9",
            lambda: self._queue_action(DisplayRequest("scale", value=-1)),
        )
        menu.addAction(
            "Raise brightness + contrast  ·  Ctrl+Alt+F10",
            lambda: self._queue_action(DisplayRequest("scale", value=1)),
        )
        return menu

    def dispose(self) -> None:
        if self._listener is not None:
            self._listener.stop()
        self.ctx.window.removeEventFilter(self)
        self._pressed_vks.clear()
        self._actions.put(None)

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "brightness_step",
                "Brightness step",
                "int",
                "Points to adjust brightness/contrast per hotkey press.",
                minimum=1,
                maximum=20,
                step=1,
                default=BRIGHTNESS_STEP_POINTS,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        step = int(values.get("brightness_step", self._brightness_step))
        if step != self._brightness_step:
            self._brightness_step = step
            if self._tile is not None:
                self._tile.subtitle(
                    f"Ctrl+Alt+F9/F10: brightness ±{self._brightness_step} points; "
                    "contrast follows its ratio"
                    if self._hotkeys_available
                    else "Hotkeys unavailable · install pynput"
                )

    def eventFilter(self, watched: QObject, event: QEvent) -> bool:
        if (
            watched is self.ctx.window
            and event.type() == QEvent.Type.WindowDeactivate
        ):
            self._pressed_vks.clear()
        return super().eventFilter(watched, event)

    def _add_slider_row(
        self, layout: QVBoxLayout, control: DisplayControl, label: str
    ) -> None:
        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        row.setSpacing(5)

        name = QLabel(label)
        name.setObjectName("TileSubtitle")
        name.setFixedWidth(66)
        slider = NoWheelSlider(Qt.Orientation.Horizontal)
        slider.setRange(0, 100)
        slider.setPageStep(5)
        slider.setSingleStep(1)
        slider.setEnabled(False)
        slider.setAccessibleName(f"Monitor {label.lower()}")
        value_label = QLabel("--")
        value_label.setObjectName("TileSubtitle")
        value_label.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        value_label.setFixedWidth(28)
        slider.valueChanged.connect(
            lambda value, target=control: self._on_slider_changed(target, value)
        )
        slider.sliderReleased.connect(
            lambda target=control: self._commit_slider(target)
        )
        row.addWidget(name)
        row.addWidget(slider, 1)
        row.addWidget(value_label)
        layout.addLayout(row)

        timer = QTimer(self)
        timer.setSingleShot(True)
        timer.setInterval(180)
        timer.timeout.connect(lambda target=control: self._commit_slider(target))
        self._sliders[control] = slider
        self._value_labels[control] = value_label
        self._slider_timers[control] = timer

    def _queue_action(self, action: DisplayRequest) -> None:
        self._actions.put(action)

    def _run_actions(self) -> None:
        while True:
            action = self._actions.get()
            if action is None:
                return

            try:
                from monitorcontrol import VCPError, get_monitors

                monitors = get_monitors()
                if not monitors:
                    raise RuntimeError("No DDC/CI monitors were found")

                if action.kind == "discover":
                    self._inventory_ready.emit(
                        monitor_names(
                            monitors,
                            (VCPError, OSError, UnicodeError, ValueError),
                        )
                    )
                    continue
                if action.kind == "read":
                    index = self._require_index(action)
                    self._emit_monitor_reading(index, read_monitor_values(monitors[index]))
                    continue
                if action.kind == "set":
                    index, control, value = self._require_set(action)
                    actual_value = set_monitor_value(
                        monitors, index, control, value
                    )
                    self._emit_monitor_reading(
                        index, read_monitor_values(monitors[index])
                    )
                    self._action_finished.emit(
                        True, f"{control.title()} set to {actual_value}"
                    )
                    continue

                if action.value not in (-1, 1):
                    raise ValueError("Linked adjustment direction must be -1 or 1")
                indices = monitor_indices_at_point(monitors, *cursor_position())
                result = scale_monitors(
                    monitors,
                    indices,
                    action.value,
                    self._scale_ratios,
                    recoverable_errors=(VCPError,),
                )
                for index, (brightness, contrast) in result.updated.items():
                    self._monitor_updated.emit(
                        index, brightness, contrast, "", ""
                    )
                if result.errors:
                    errors = "; ".join(
                        f"monitor {index + 1}: {error}"
                        for index, error in result.errors.items()
                    )
                    self._action_finished.emit(
                        False, f"Display adjustment incomplete: {errors}"
                    )
                    continue
                direction = "raised" if action.value > 0 else "lowered"
                self._action_finished.emit(
                    True,
                    f"Brightness {direction} by {BRIGHTNESS_STEP_POINTS} points; "
                    "contrast follows its ratio",
                )
            except Exception as exc:
                log.exception("Display control action %s failed", action.kind)
                self._action_finished.emit(False, f"Display control failed: {exc}")

    @staticmethod
    def _require_index(action: DisplayRequest) -> int:
        if action.monitor_index is None:
            raise RuntimeError("Monitor index is missing")
        return action.monitor_index

    @staticmethod
    def _require_set(action: DisplayRequest) -> tuple[int, DisplayControl, int]:
        if (
            action.monitor_index is None
            or action.control is None
            or action.value is None
        ):
            raise RuntimeError("Manual slider action is incomplete")
        return action.monitor_index, action.control, action.value

    def _emit_monitor_reading(self, index: int, reading: MonitorReading) -> None:
        self._monitor_updated.emit(
            index,
            reading.brightness,
            reading.contrast,
            reading.brightness_error,
            reading.contrast_error,
        )

    def _apply_inventory(self, names: list[str]) -> None:
        combo = self._monitor_combo
        if combo is None:
            return
        combo.blockSignals(True)
        combo.clear()
        for index, name in enumerate(names):
            combo.addItem(name, index)
        combo.blockSignals(False)
        combo.setEnabled(bool(names))
        if names:
            self._refresh_selected()
        elif self._tile is not None:
            self._tile.subtitle("No DDC/CI monitors were found")
            self._tile.set_status("muted")

    def _on_monitor_changed(self, _index: int) -> None:
        for timer in self._slider_timers.values():
            timer.stop()
        for slider in self._sliders.values():
            slider.setEnabled(False)
        self._refresh_selected()

    def _refresh_selected(self) -> None:
        if self._monitor_combo is None:
            return
        index = self._monitor_combo.currentData()
        if isinstance(index, int):
            self._queue_action(DisplayRequest("read", monitor_index=index))

    def _on_slider_changed(self, control: DisplayControl, value: int) -> None:
        self._value_labels[control].setText(str(value))
        if not self._syncing_controls:
            self._slider_timers[control].start()

    def _commit_slider(self, control: DisplayControl) -> None:
        self._slider_timers[control].stop()
        if self._syncing_controls or self._monitor_combo is None:
            return
        index = self._monitor_combo.currentData()
        if isinstance(index, int):
            self._queue_action(
                DisplayRequest(
                    "set",
                    monitor_index=index,
                    control=control,
                    value=self._sliders[control].value(),
                )
            )

    def _apply_monitor_state(
        self,
        index: int,
        brightness: int | None,
        contrast: int | None,
        brightness_error: str,
        contrast_error: str,
    ) -> None:
        if self._monitor_combo is None or self._monitor_combo.currentData() != index:
            return
        self._syncing_controls = True
        try:
            controls: tuple[tuple[DisplayControl, int | None, str], ...] = (
                ("brightness", brightness, brightness_error),
                ("contrast", contrast, contrast_error),
            )
            for control, value, error in controls:
                slider = self._sliders[control]
                label = self._value_labels[control]
                slider.setEnabled(value is not None)
                slider.setToolTip(error or f"Set {control}")
                label.setText("--" if value is None else str(value))
                if value is not None:
                    slider.setValue(value)
        finally:
            self._syncing_controls = False

        if self._tile is not None:
            errors = [
                f"{name}: {error}"
                for name, error in (
                    ("brightness", brightness_error),
                    ("contrast", contrast_error),
                )
                if error
            ]
            self._tile.subtitle(
                " · ".join(errors)
                if errors
                else f"{self._monitor_combo.currentText()}"
            )

    def _show_action_result(self, success: bool, message: str) -> None:
        if self._tile is None:
            return
        self._tile.subtitle(message)
        self._tile.set_status("success" if success else "danger")


PLUGIN = DisplayPlugin
