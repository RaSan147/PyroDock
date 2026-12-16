from __future__ import annotations

import logging
import threading
from collections.abc import Callable

from PySide6.QtCore import QTimer, Qt, Signal
from PySide6.QtGui import QGuiApplication
from PySide6.QtWidgets import QHBoxLayout, QMenu, QPushButton, QWidget

from ...core.plugin import Plugin, PluginContext
from ...ui.widgets import CopyableLabel, NoWheelComboBox, Tile
from .controller import VpnController

log = logging.getLogger(__name__)


class VpnPlugin(Plugin):
    id = "vpn"
    name = "VPN"
    icon = "shield"
    priority = 5

    _status_ready = Signal(dict)
    _action_finished = Signal(bool, str)
    _ip_ready = Signal(str, str)

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._controller = VpnController()
        self._status: dict = {}
        self._active_ovpn_profile = ""
        self._public_ip = ""
        self._ip_error = ""
        self._ip_refreshing = False
        self._ip_label: CopyableLabel | None = None
        self._status_ready.connect(self._apply_status)
        self._action_finished.connect(self._show_action_result)
        self._ip_ready.connect(self._apply_public_ip)
        self._polling = False
        self._notice = ""

        self._timer = QTimer(self)
        self._timer.timeout.connect(self._poll)
        self._timer.start(3000)
        self._notice_timer = QTimer(self)
        self._notice_timer.setSingleShot(True)
        self._notice_timer.timeout.connect(self._clear_notice)
        self._ip_timer = QTimer(self)
        self._ip_timer.timeout.connect(self._refresh_public_ip)
        self._ip_timer.start(60_000)
        self._poll()
        self._refresh_public_ip()

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("VPN").subtitle("Checking...")
        tile.action("close", "Disconnect all", self._disconnect_all)
        self._copy_ip_action = tile.action("copy", "Copy public IP", self._copy_public_ip)
        self._copy_ip_action.setEnabled(False)
        detail = QWidget()
        detail_layout = QHBoxLayout(detail)
        detail_layout.setContentsMargins(0, 2, 0, 0)
        detail_layout.setSpacing(6)

        self._ip_label = CopyableLabel()
        self._ip_label.setObjectName("TileSubtitle")

        self._profile_combo = NoWheelComboBox()
        self._profile_combo.setStyleSheet(
            "QComboBox { background: rgba(255,255,255,0.06); border: 1px solid rgba(255,255,255,0.10);"
            " border-radius: 6px; padding: 3px 8px; font-size: 11px; min-width: 110px; }"
            "QComboBox::drop-down { border: none; width: 18px; }"
            "QComboBox QAbstractItemView { background: #14171f; border: 1px solid rgba(255,255,255,0.12);"
            " selection-background-color: rgba(255,255,255,0.12); }"
        )
        self._profile_combo.addItem("Cloudflare WARP", ("warp", ""))
        for prof in self._controller.list_openvpn_profiles():
            self._profile_combo.addItem(f"OVPN: {prof}", ("ovpn", prof))

        self._profile_combo.currentIndexChanged.connect(self._update_profile_btn)

        self._profile_btn = QPushButton("Connect")
        self._profile_btn.setObjectName("ActionButton")
        self._profile_btn.setFixedHeight(24)
        self._profile_btn.setStyleSheet("padding: 0 10px; font-size: 11px;")
        self._profile_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._profile_btn.clicked.connect(self._on_profile_btn_clicked)

        detail_layout.addWidget(self._ip_label, 1)
        detail_layout.addWidget(self._profile_combo)
        detail_layout.addWidget(self._profile_btn)
        tile.add_detail_widget(detail)
        self._update_ip_label()
        self._tile = tile
        return tile

    def header_text(self) -> tuple[str, str]:
        if not self._status:
            return ("VPN ...", "muted")
        warp = self._status.get("warp", "")
        ovpn = self._status.get("openvpn", "")
        if warp == "Connected":
            return ("WARP", "success")
        if ovpn == "Connected":
            return ("OVPN", "success")
        if warp == "Connecting" or ovpn == "Connecting":
            return ("VPN ...", "warning")
        return ("VPN off", "muted")

    def header_subtext(self) -> str:
        if self._public_ip:
            return f"IP: {self._public_ip}"
        if self._ip_error:
            return "IP: unavailable"
        return "IP: checking..."

    def header_subtext_value(self) -> str:
        return self._public_ip

    def primary_action(self) -> None:
        self._on_profile_btn_clicked()

    def menu(self) -> QMenu | None:
        m = QMenu()
        m.addAction("Refresh", self._poll)
        m.addSeparator()
        m.addAction(
            "WARP connect",
            lambda _checked=False: self._run_async(
                self._controller.warp_connect, "WARP connect requested"
            ),
        )
        m.addAction(
            "WARP disconnect",
            lambda _checked=False: self._run_async(
                self._controller.warp_disconnect, "WARP disconnect requested"
            ),
        )
        m.addSeparator()
        m.addAction(
            "Disconnect all",
            lambda _checked=False: self._run_async(
                self._controller.disconnect_all, "Disconnect all requested"
            ),
        )
        return m

    def dispose(self) -> None:
        self._timer.stop()
        self._notice_timer.stop()
        self._ip_timer.stop()

    def _poll(self) -> None:
        if self._polling:
            return
        self._polling = True

        def _work():
            try:
                status = self._controller.get_status()
                self._status_ready.emit(status)
            except Exception:
                log.exception("VPN poll failed")
            finally:
                self._polling = False

        threading.Thread(target=_work, daemon=True).start()

    def _apply_status(self, status: dict) -> None:
        prev_warp = self._status.get("warp")
        prev_ovpn = self._status.get("openvpn")
        self._status = status
        if (
            (status.get("warp") == "Connected" and prev_warp != "Connected")
            or (status.get("openvpn") == "Connected" and prev_ovpn != "Connected")
            or (status.get("warp") == "Disconnected" and prev_warp == "Connected")
            or (status.get("openvpn") == "Disconnected" and prev_ovpn == "Connected")
        ):
            self._refresh_public_ip()
        if self._tile is None:
            return

        warp = status.get("warp", "error")
        ovpn = status.get("openvpn", "Disconnected")
        installed = status.get("installed", {})

        if not installed.get("warp") and not installed.get("openvpn"):
            self._tile.title("No VPN installed")
            subtitle = "Install WARP or OpenVPN"
            self._tile.set_status("muted")
        else:
            self._tile.title(f"WARP: {self._humanize(warp)}")
            subtitle = f"OpenVPN: {ovpn}"
            if warp == "Connected" or ovpn == "Connected":
                self._tile.set_status("success")
            elif warp == "Connecting":
                self._tile.set_status("warning")
            else:
                self._tile.set_status("muted")

        if self._notice:
            subtitle = f"{subtitle}  ·  {self._notice}"
        if status.get("openvpn") != "Connected":
            self._active_ovpn_profile = ""
        self._tile.subtitle(subtitle)
        self._update_profile_btn()
        self.header_changed.emit()

    @staticmethod
    def _humanize(state: str) -> str:
        return {
            "Connected": "Connected",
            "Disconnected": "Disconnected",
            "Connecting": "Connecting...",
            "not_installed": "not installed",
            "error": "error",
        }.get(state, state)

    def _run_async(self, fn: Callable[[], None], description: str) -> None:
        def _work():
            try:
                fn()
            except Exception as exc:
                log.exception("VPN action failed")
                self._action_finished.emit(False, str(exc))
            else:
                self._action_finished.emit(True, description)

        threading.Thread(target=_work, daemon=True).start()

    def _refresh_public_ip(self) -> None:
        if self._ip_refreshing:
            return
        self._ip_refreshing = True

        def _work() -> None:
            last_exc: Exception | None = None
            try:
                for attempt in range(4):
                    try:
                        address = self._controller.get_public_ip()
                        self._ip_ready.emit(address, "")
                        return
                    except Exception as exc:
                        last_exc = exc
                        if attempt < 3:
                            import time
                            time.sleep(1.5)
                log.warning("public IP lookup failed after retries: %s", last_exc)
                self._ip_ready.emit("", str(last_exc or "lookup failed"))
            finally:
                self._ip_refreshing = False

        threading.Thread(target=_work, daemon=True, name="public-ip").start()

    def _apply_public_ip(self, address: str, error: str) -> None:
        self._public_ip = address
        self._ip_error = error
        self._update_ip_label()
        self.header_changed.emit()

    def _update_ip_label(self) -> None:
        if self._ip_label is None:
            return
        if self._public_ip:
            self._ip_label.setText(f"Public IP: {self._public_ip}")
            self._ip_label.setToolTip(
                "Click to copy public IP · Looked up using multiple public IP sources"
            )
            self._ip_label.set_copy_value(self._public_ip)
            self._copy_ip_action.setEnabled(True)
        elif self._ip_error:
            self._ip_label.setText("Public IP lookup failed")
            self._ip_label.setToolTip(self._ip_error)
            self._ip_label.set_copy_value("")
            self._copy_ip_action.setEnabled(False)
        else:
            self._ip_label.setText("Public IP: checking...")
            self._ip_label.setToolTip("Looked up using multiple public IP sources")
            self._ip_label.set_copy_value("")
            self._copy_ip_action.setEnabled(False)

    def _copy_public_ip(self) -> None:
        if self._public_ip:
            QGuiApplication.clipboard().setText(self._public_ip)

    def _show_action_result(self, success: bool, message: str) -> None:
        self._notice = message if success else f"Action failed: {message}"
        self._notice_timer.start(7000)
        self._apply_status(self._status)
        self._poll()
        self._refresh_public_ip()

    def _clear_notice(self) -> None:
        self._notice = ""
        self._apply_status(self._status)

    def _selected_is_connected(self) -> bool:
        data = self._profile_combo.currentData() if hasattr(self, "_profile_combo") else None
        if not data:
            return False
        kind, name = data
        if kind == "warp":
            return self._status.get("warp") == "Connected"
        if self._status.get("openvpn") != "Connected":
            return False
        active = self._status.get("openvpn_profile") or self._active_ovpn_profile
        if active:
            return active == name
        return False

    def _update_profile_btn(self) -> None:
        if hasattr(self, "_profile_btn"):
            self._profile_btn.setText("Disconnect" if self._selected_is_connected() else "Connect")

    def _on_profile_btn_clicked(self) -> None:
        if self._selected_is_connected():
            data = self._profile_combo.currentData()
            if not data:
                return
            kind = data[0]
            if kind == "warp":
                self._run_async(
                    self._controller.warp_disconnect,
                    "WARP disconnect requested",
                )
            elif kind == "ovpn":
                self._run_async(
                    self._controller.openvpn_disconnect_all,
                    "OpenVPN disconnect requested",
                )
        else:
            self._connect_selected_profile()

    def _connect_selected_profile(self) -> None:
        data = self._profile_combo.currentData()
        if not data:
            return
        kind, name = data
        if kind == "warp":
            self._run_async(self._controller.warp_connect, "WARP connect requested")
        elif kind == "ovpn" and name:
            self._active_ovpn_profile = name
            self._run_async(
                lambda: self._controller.openvpn_connect(name),
                f"Connecting {name}...",
            )

    def _toggle_warp(self) -> None:
        self.primary_action()

    def _disconnect_all(self) -> None:
        self._run_async(self._controller.disconnect_all, "Disconnect all requested")
