from __future__ import annotations

from PySide6.QtCore import Qt, Slot
from PySide6.QtWidgets import (
    QApplication,
    QHBoxLayout,
    QLabel,
    QMenu,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from ...battray.hid import WindowsHidTransport
from ...battray.poller import DevicePoller
from ...core.plugin import Plugin, PluginContext, SettingField
from ...core.sampler import PeriodicSampler
from ...ui.icons import get_icon
from ...ui.theme import Colors
from ...ui.widgets import Tile

_KIND_ICONS = {
    "Mouse": "mouse",
    "Headset": "headset",
    "Gamepad": "gamepad",
    "Keyboard": "keyboard",
    "Speaker": "speaker",
    "Phone": "phone",
    "Bluetooth": "bluetooth",
    "Laptop": "battery",
    "Ups": "battery",
}


def _kind_icon(kind) -> str:
    return _KIND_ICONS.get(str(kind), "")


class DeviceRow(QWidget):
    def __init__(
        self,
        device,
        pinned: bool = False,
        on_pin_toggle=None,
        parent: QWidget | None = None,
    ):
        super().__init__(parent)
        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(1)
        header = QWidget()
        header_layout = QVBoxLayout(header)
        header_layout.setContentsMargins(0, 0, 0, 0)
        header_layout.setSpacing(0)
        name_row = QWidget()
        name_row_layout = QHBoxLayout(name_row)
        name_row_layout.setContentsMargins(0, 0, 0, 0)
        name_row_layout.setSpacing(5)
        kind_name = str(device.kind)
        icon_name = _kind_icon(kind_name)
        if icon_name:
            kind_icon = QLabel()
            kind_icon.setPixmap(get_icon(icon_name, Colors.TEXT_SECONDARY, 11).pixmap(11, 11))
            kind_icon.setFixedSize(11, 11)
            kind_icon.setToolTip(kind_name)
            name_row_layout.addWidget(kind_icon)
        name = QLabel(device.name)
        name.setStyleSheet(f"font-size: 11px; color: {Colors.TEXT_PRIMARY};")
        name.setToolTip(device.id)
        name_row_layout.addWidget(name, 1)
        pin_btn = QLabel("\U0001F4CC" if pinned else "\U0001F5CC")
        pin_btn.setStyleSheet(
            f"font-size: 12px; color: {Colors.ACCENT if pinned else Colors.TEXT_SECONDARY};"
        )
        pin_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        pin_btn.setToolTip("Unpin device" if pinned else "Pin device")
        pin_btn.mousePressEvent = lambda _e: on_pin_toggle(device.id) if on_pin_toggle else None
        name_row_layout.addWidget(pin_btn, alignment=Qt.AlignmentFlag.AlignRight)
        header_layout.addWidget(name_row)
        meta = QLabel(
            f"{device.status}"
            + (f" · {device.percent}%" if device.percent is not None else " · --")
        )
        meta.setStyleSheet(f"font-size: 10px; color: {Colors.TEXT_SECONDARY};")
        header_layout.addWidget(meta)
        layout.addWidget(header)
        self._pinned = pinned
        self._device_id = device.id
        self._on_pin_toggle = on_pin_toggle


class DeviceList(QWidget):
    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.scroll = QScrollArea(self)
        self.scroll.setWidgetResizable(True)
        self.scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        self.scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.scroll.setFixedHeight(168)
        host = QWidget()
        self.layout = QVBoxLayout(host)
        self.layout.setContentsMargins(2, 2, 2, 2)
        self.layout.setSpacing(3)
        self.scroll.setWidget(host)
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.addWidget(self.scroll)

    def set_devices(
        self,
        devices,
        pinned_id: str | None = None,
        on_pin_toggle=None,
    ) -> None:
        while self.layout.count():
            item = self.layout.takeAt(0)
            widget = item.widget()
            if widget is not None:
                widget.deleteLater()
        for device in devices[:8]:
            self.layout.addWidget(
                DeviceRow(
                    device,
                    pinned=pinned_id == device.id,
                    on_pin_toggle=on_pin_toggle,
                )
            )
        if len(devices) > 8:
            more = QLabel(f"+{len(devices) - 8} more")
            more.setStyleSheet(f"font-size: 10px; color: {Colors.TEXT_SECONDARY};")
            self.layout.addWidget(more)
        if not devices:
            empty = QLabel("No devices detected")
            empty.setStyleSheet(f"font-size: 11px; color: {Colors.TEXT_SECONDARY};")
            self.layout.addWidget(empty)


class DevicesPlugin(Plugin):
    id = "devices"
    name = "Devices"
    icon = "activity"
    priority = 20

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        config_dir = ctx.config.path.parent
        history_path = config_dir / "battray_history.ini"
        self._poller = DevicePoller(history_path=history_path)
        self._transport: WindowsHidTransport | None = None
        self._devices = []
        self._pinned_id: str | None = ctx.config.get("pinned_device_id", default=None)
        self._list: DeviceList | None = None
        self._sampler = PeriodicSampler(
            self._sample,
            float(self.ctx.config.get("interval_seconds", default=15)),
            "devices-poll",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("Devices").subtitle("Scanning...")
        self._tile = tile
        self._list = DeviceList()
        tile.add_detail_widget(self._list)
        tile.action("refresh", "Refresh devices", self._refresh)
        if self._devices:
            self._apply_devices(self._devices)
        self._refresh()
        self._sampler.start()
        return tile

    def header_text(self) -> tuple[str, str]:
        if not self._devices:
            return ("Devices", "muted")
        pinned = next(
            (d for d in self._devices if d.id == self._pinned_id), None
        )
        prefix = "\U0001F4CC " if pinned else ""
        lowest = min(
            (device.percent for device in self._devices if device.percent is not None),
            default=None,
        )
        status = "danger" if lowest is not None and lowest <= 15 else "warning" if lowest is not None and lowest <= 30 else "success"
        label = f"{prefix}{len(self._devices)} device{'s' if len(self._devices) != 1 else ''}"
        return (label, status)

    def header_controls(self):
        return [("refresh", "Refresh devices", self._refresh, Colors.ACCENT)]

    def menu(self) -> QMenu | None:
        menu = QMenu()
        menu.addAction("Refresh now", self._refresh)
        if self._devices:
            for device in self._devices[:8]:
                label = (
                    f"Unpin {device.name}"
                    if device.id == getattr(self, "_pinned_id", None)
                    else f"Pin {device.name}"
                )
                menu.addAction(label, lambda d=device.id: self._toggle_pin(d))
            menu.addSeparator()
        menu.addAction("Copy device list", self._copy_list)
        return menu

    def dispose(self) -> None:
        self._sampler.stop()
        self._poller.flush_history()

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "interval_seconds",
                "Poll interval",
                "int",
                "How often device battery levels are polled.",
                minimum=5,
                maximum=300,
                step=5,
                default=15,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        interval = float(values.get("interval_seconds", self._sampler._interval))
        if interval != self._sampler._interval:
            self._sampler.stop()
            self._sampler = PeriodicSampler(
                self._sample,
                interval,
                "devices-poll",
                self,
            )
            self._sampler.sample_ready.connect(self._apply_sample)
            self._sampler.start()

    def _refresh(self) -> None:
        self._sampler.request()

    def _sample(self):
        if self._transport is None:
            try:
                self._transport = WindowsHidTransport()
            except (OSError, RuntimeError, ValueError, ImportError, AttributeError):
                self._devices = []
                self.header_changed.emit()
                return None
        try:
            self._devices = self._poller.poll_all(
                self._transport,
                include_system_power=True,
            )
        except (OSError, RuntimeError, ValueError, ImportError, AttributeError):
            self._devices = []
        return self._devices

    @Slot(object, float)
    def _apply_sample(self, devices, sampled_at: float) -> None:
        self._devices = devices or []
        self._apply_devices(self._devices)
        self._poller.flush_history()

    def _apply_devices(self, devices) -> None:
        if self._list is not None:
            self._list.set_devices(
                devices,
                pinned_id=getattr(self, "_pinned_id", None),
                on_pin_toggle=getattr(self, "_toggle_pin", None),
            )
        if self._tile is not None:
            if devices:
                lowest = min(
                    (device.percent for device in devices if device.percent is not None),
                    default=None,
                )
                status = "danger" if lowest is not None and lowest <= 15 else "warning" if lowest is not None and lowest <= 30 else "success"
                self._tile.title("Devices")
                self._tile.subtitle(
                    f"{len(devices)} device{'s' if len(devices) != 1 else ''}"
                    + (f" · lowest {lowest}%" if lowest is not None else "")
                )
                self._tile.set_status(status)
            else:
                self._tile.title("Devices")
                self._tile.subtitle("No devices detected")
                self._tile.set_status("muted")
        self.header_changed.emit()

    def _toggle_pin(self, device_id: str) -> None:
        pinned = getattr(self, "_pinned_id", None)
        if pinned == device_id:
            self._pinned_id = None
        else:
            self._pinned_id = device_id
        self.ctx.config.set(self._pinned_id, "pinned_device_id")
        if self._list is not None:
            self._list.set_devices(
                self._devices,
                pinned_id=self._pinned_id,
                on_pin_toggle=self._toggle_pin,
            )
        self.header_changed.emit()

    def _copy_list(self) -> None:
        text = "\n".join(
            f"{device.name}: {device.percent if device.percent is not None else '--'}% ({device.status})"
            for device in self._devices
        )
        QApplication.clipboard().setText(text)