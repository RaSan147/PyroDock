from __future__ import annotations

import logging
import threading
from collections.abc import Callable

from PySide6.QtCore import QTimer, Qt, Signal
from PySide6.QtGui import QGuiApplication
from PySide6.QtWidgets import QHBoxLayout, QMenu, QPushButton, QVBoxLayout, QWidget

from ...core.plugin import Plugin, PluginContext, SettingField
from ...ui.widgets import CopyableLabel, NoWheelComboBox, SearchableComboBox, Tile
from .controller import NORD_COUNTRIES, VpnController, find_nordvpn

log = logging.getLogger(__name__)


class VpnPlugin(Plugin):
    id = "vpn"
    name = "VPN"
    icon = "shield"
    priority = 5

    _status_ready = Signal(dict)
    _action_finished = Signal(bool, str)
    _ip_ready = Signal(str, str)
    _nord_countries_ready = Signal(object, str)
    _nord_servers_ready = Signal(object, str)

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._controller = VpnController()
        self._status: dict = {}
        self._active_ovpn_profile = ""
        self._public_ip = ""
        self._ip_error = ""
        self._ip_hidden = bool(
            ctx.config.get("hide_ip_by_default", default=False)
        )
        self._footer_ip_hidden = bool(
            ctx.config.get("show_ip_in_footer", default=True)
        ) is False
        self._ip_refreshing = False
        self._ip_label: CopyableLabel | None = None
        self._status_ready.connect(self._apply_status)
        self._action_finished.connect(self._show_action_result)
        self._ip_ready.connect(self._apply_public_ip)
        self._nord_countries_ready.connect(self._apply_nord_countries)
        self._nord_servers_ready.connect(self._apply_nord_servers)
        self._polling = False
        self._notice = ""

        self._poll_interval = int(
            ctx.config.get("poll_interval_seconds", default=3)
        )
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._poll)
        self._timer.start(self._poll_interval * 1000)
        self._notice_timer = QTimer(self)
        self._notice_timer.setSingleShot(True)
        self._notice_timer.timeout.connect(self._clear_notice)
        self._ip_timer = QTimer(self)
        self._ip_timer.timeout.connect(self._refresh_public_ip)
        self._ip_timer.start(60_000)
        self._poll()
        self._refresh_public_ip()
        if find_nordvpn() is not None:
            self._load_nord_countries()

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("VPN").subtitle("Checking...")
        tile.action("close", "Disconnect all", self._disconnect_all)
        self._copy_ip_action = tile.action("copy", "Copy public IP", self._copy_public_ip)
        self._copy_ip_action.setEnabled(False)
        detail = QWidget()
        detail_layout = QVBoxLayout(detail)
        detail_layout.setContentsMargins(0, 2, 0, 0)
        detail_layout.setSpacing(4)
        profile_row = QHBoxLayout()
        profile_row.setSpacing(6)
        button_row = QHBoxLayout()
        button_row.setSpacing(6)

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
        if find_nordvpn() is not None:
            self._profile_combo.addItem("NordVPN", ("nord", ""))
        for prof in self._controller.list_openvpn_profiles():
            self._profile_combo.addItem(f"OVPN: {prof}", ("ovpn", prof))

        self._country_combo = SearchableComboBox()
        self._country_combo.setStyleSheet(self._profile_combo.styleSheet())
        self._country_combo.addItem("Recommended", ("", 0))
        for country in NORD_COUNTRIES:
            self._country_combo.addItem(country, (country, 0))
        self._country_combo.setVisible(False)
        self._country_combo.setMinimumWidth(120)
        self._country_combo.currentIndexChanged.connect(self._on_country_changed)

        self._server_combo = SearchableComboBox()
        self._server_combo.setStyleSheet(self._profile_combo.styleSheet())
        self._server_combo.addItem("Any server", "")
        self._server_combo.setVisible(False)
        self._server_combo.setMinimumWidth(140)

        self._profile_combo.currentIndexChanged.connect(self._update_profile_btn)

        self._profile_btn = QPushButton("Connect")
        self._profile_btn.setObjectName("ActionButton")
        self._profile_btn.setFixedHeight(24)
        self._profile_btn.setStyleSheet("padding: 0 10px; font-size: 11px;")
        self._profile_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._profile_btn.clicked.connect(self._on_profile_btn_clicked)

        profile_row.addWidget(self._ip_label, 1)
        profile_row.addWidget(self._profile_combo)
        button_row.addStretch(1)
        button_row.addWidget(self._country_combo)
        button_row.addWidget(self._server_combo)
        button_row.addWidget(self._profile_btn)
        detail_layout.addLayout(profile_row)
        detail_layout.addLayout(button_row)
        tile.add_detail_widget(detail)
        self._update_ip_label()
        self._tile = tile
        return tile

    @staticmethod
    def _clients(status: dict) -> list[tuple[str, str, str]]:
        """State, tile title, and pill label for each client. Add new clients here."""
        profile = (status.get("openvpn_profile") or "").strip() or "OpenVPN"
        return [
            (status.get("warp", ""), "WARP", "WARP"),
            (status.get("nord", ""), "NordVPN", "NORD"),
            (status.get("openvpn", ""), profile, "OVPN"),
        ]

    def header_text(self) -> tuple[str, str]:
        if not self._status:
            return ("VPN ...", "muted")
        connected = [
            header for state, _title, header in self._clients(self._status) if state == "Connected"
        ]
        if connected:
            return (connected[0], "success")
        if any(state == "Connecting" for state, _title, _header in self._clients(self._status)):
            return ("VPN ...", "warning")
        return ("VPN off", "muted")

    @staticmethod
    def _mask_ip(ip: str) -> str:
        """Bullets for digits/hex letters, keeping separators (same shape)."""
        return "".join("\u2022" if c.isalnum() else c for c in ip)

    def header_subtext(self) -> str:
        if self._footer_ip_hidden:
            return ""
        if self._public_ip:
            if self._ip_hidden:
                return f"IP: {self._mask_ip(self._public_ip)}"
            return f"IP: {self._public_ip}"
        if self._ip_error:
            return "IP: unavailable"
        return "IP: checking..."

    def header_subtext_value(self) -> str:
        return "" if self._ip_hidden or self._footer_ip_hidden else self._public_ip

    def header_subtext_control(self):
        if self._footer_ip_hidden or not self._public_ip:
            return None
        if self._ip_hidden:
            return ("eye-off", "Show IP address", self._toggle_ip_hidden)
        return ("eye", "Hide IP address", self._toggle_ip_hidden)

    def _toggle_ip_hidden(self) -> None:
        self._ip_hidden = not self._ip_hidden
        self._update_ip_label()
        self.header_changed.emit()

    def _toggle_footer_ip(self) -> None:
        self._footer_ip_hidden = not self._footer_ip_hidden
        self.header_changed.emit()

    def primary_action(self) -> None:
        self._on_profile_btn_clicked()

    def menu(self) -> QMenu | None:
        m = QMenu()
        m.addAction("Refresh", self._poll)
        m.addAction(
            "Show IP address" if self._ip_hidden else "Hide IP address",
            self._toggle_ip_hidden,
        )
        m.addAction(
            "Show IP in footer" if self._footer_ip_hidden else "Hide IP from footer",
            self._toggle_footer_ip,
        )
        m.addSeparator()
        if self._status.get("nord") == "Connected":
            m.addAction(
                "NordVPN disconnect",
                lambda _checked=False: self._run_async(
                    self._controller.nord_disconnect, "NordVPN disconnect requested"
                ),
            )
        elif self._status.get("installed", {}).get("nord"):
            m.addAction(
                "NordVPN connect",
                lambda _checked=False: self._run_async(
                    lambda: self._controller.nord_connect(
                        self._selected_country(), self._selected_server()
                    ),
                    "NordVPN connect requested",
                ),
            )
        if self._status.get("warp") == "Connected":
            m.addAction(
                "WARP disconnect",
                lambda _checked=False: self._run_async(
                    self._controller.warp_disconnect, "WARP disconnect requested"
                ),
            )
        else:
            m.addAction(
                "WARP connect",
                lambda _checked=False: self._run_async(
                    self._controller.warp_connect, "WARP connect requested"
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

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "poll_interval_seconds",
                "Poll interval",
                "int",
                "How often VPN status is polled.",
                minimum=1,
                maximum=60,
                step=1,
                default=3,
            ),
            SettingField(
                "hide_ip_by_default",
                "Hide IP by default",
                "toggle",
                "Start with the public IP address masked.",
                default=False,
            ),
            SettingField(
                "show_ip_in_footer",
                "Show IP in footer",
                "toggle",
                "Display the public IP in the dock header pill.",
                default=True,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        interval = int(values.get("poll_interval_seconds", self._poll_interval))
        if interval != self._poll_interval:
            self._poll_interval = interval
            self._timer.stop()
            self._timer.start(interval * 1000)
        self._ip_hidden = bool(values.get("hide_ip_by_default", self._ip_hidden))
        self._footer_ip_hidden = not bool(
            values.get("show_ip_in_footer", not self._footer_ip_hidden)
        )
        self.header_changed.emit()

    def _poll(self) -> None:
        if self._polling:
            return
        self._polling = True

        def _work():
            try:
                status = self._controller.get_status()
                self._status_ready.emit(status)
            except RuntimeError:
                pass
            except Exception:
                log.exception("VPN poll failed")
            finally:
                self._polling = False

        threading.Thread(target=_work, daemon=True).start()

    def _apply_status(self, status: dict) -> None:
        previous = [
            header
            for state, _title, header in self._clients(self._status)
            if state == "Connected"
        ]
        self._status = status
        current = [
            header for state, _title, header in self._clients(status) if state == "Connected"
        ]
        if previous != current:
            self._refresh_public_ip()
        if self._tile is None:
            return

        clients = self._clients(status)
        installed = status.get("installed", {})
        if not any(installed.get(name) for name in ("warp", "nord", "openvpn")):
            self._tile.title("No VPN installed")
            subtitle = "Install WARP, NordVPN, or OpenVPN"
            self._tile.set_status("muted")
        else:
            connected = [title for state, title, _header in clients if state == "Connected"]
            if connected:
                self._tile.title(" · ".join(connected))
                self._tile.set_status("success")
            elif any(state == "Connecting" for state, _title, _header in clients):
                self._tile.title("Connecting...")
                self._tile.set_status("warning")
            else:
                self._tile.title("VPN")
                self._tile.set_status("muted")
            subtitle = ""

        if self._notice:
            subtitle = f"{subtitle}  ·  {self._notice}" if subtitle else self._notice
        if status.get("openvpn") != "Connected":
            self._active_ovpn_profile = ""
        self._tile.subtitle(subtitle)
        self._update_profile_btn()
        self.header_changed.emit()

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
            shown = self._mask_ip(self._public_ip) if self._ip_hidden else self._public_ip
            self._ip_label.setText(f"Public IP: {shown}")
            self._ip_label.setToolTip(
                "Click to copy public IP · Looked up using multiple public IP sources"
            )
            self._ip_label.set_copy_value("" if self._ip_hidden else self._public_ip)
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
        if kind == "nord":
            return self._status.get("nord") == "Connected"
        if self._status.get("openvpn") != "Connected":
            return False
        active = self._status.get("openvpn_profile") or self._active_ovpn_profile
        if active:
            return active == name
        return False

    def _selected_country(self) -> str:
        if not hasattr(self, "_country_combo"):
            return ""
        data = self._country_combo.currentData()
        if isinstance(data, tuple) and data and isinstance(data[0], str):
            return data[0]
        return ""

    def _selected_server(self) -> str:
        if not hasattr(self, "_server_combo"):
            return ""
        data = self._server_combo.currentData()
        return data if isinstance(data, str) else ""

    def _update_profile_btn(self) -> None:
        if hasattr(self, "_profile_btn"):
            self._profile_btn.setText("Disconnect" if self._selected_is_connected() else "Connect")
        if hasattr(self, "_country_combo") and hasattr(self, "_profile_combo"):
            data = self._profile_combo.currentData()
            nord = bool(data) and data[0] == "nord"
            self._country_combo.setVisible(nord)
            self._server_combo.setVisible(nord)

    def _load_nord_countries(self) -> None:
        def work() -> None:
            try:
                rows = self._controller.nord_countries()
            except Exception as exc:
                log.warning("NordVPN country list failed: %s", exc)
                self._nord_countries_ready.emit([], str(exc))
            else:
                self._nord_countries_ready.emit(rows, "")

        threading.Thread(target=work, daemon=True, name="nord-countries").start()

    def _apply_nord_countries(self, rows: object, _error: str) -> None:
        if not isinstance(rows, list) or not rows or not hasattr(self, "_country_combo"):
            return
        current = self._selected_country()
        combo = self._country_combo
        combo.blockSignals(True)
        combo.clear()
        combo.addItem("Recommended", ("", 0))
        for name, country_id in rows:
            if isinstance(name, str):
                combo.addItem(name, (name, int(country_id)))
        index = combo.findText(current) if current else 0
        combo.setCurrentIndex(index if index >= 0 else 0)
        combo.blockSignals(False)

    def _on_country_changed(self) -> None:
        if not hasattr(self, "_server_combo"):
            return
        self._server_combo.blockSignals(True)
        self._server_combo.clear()
        self._server_combo.addItem("Any server", "")
        self._server_combo.blockSignals(False)
        data = self._country_combo.currentData()
        country_id = data[1] if isinstance(data, tuple) and len(data) > 1 else 0
        if not country_id:
            return

        def work(country_id: int = int(country_id)) -> None:
            try:
                names = self._controller.nord_servers(country_id)
            except Exception as exc:
                log.warning("NordVPN server list failed: %s", exc)
                self._nord_servers_ready.emit([], str(exc))
            else:
                self._nord_servers_ready.emit(names, "")

        threading.Thread(target=work, daemon=True, name="nord-servers").start()

    def _apply_nord_servers(self, names: object, _error: str) -> None:
        if not isinstance(names, list) or not hasattr(self, "_server_combo"):
            return
        combo = self._server_combo
        combo.blockSignals(True)
        combo.clear()
        combo.addItem("Any server", "")
        for name in names:
            if isinstance(name, str):
                combo.addItem(name, name)
        combo.setCurrentIndex(0)
        combo.blockSignals(False)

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
            elif kind == "nord":
                self._run_async(
                    self._controller.nord_disconnect,
                    "NordVPN disconnect requested",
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
        elif kind == "nord":
            country = self._selected_country()
            server = self._selected_server()
            self._run_async(
                lambda: self._controller.nord_connect(country, server),
                "NordVPN connect requested",
            )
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
