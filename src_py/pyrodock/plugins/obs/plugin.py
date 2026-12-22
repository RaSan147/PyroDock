from __future__ import annotations

import logging

from PySide6.QtCore import QTimer, Qt, Signal
from PySide6.QtWidgets import (
    QDialog,
    QDialogButtonBox,
    QFormLayout,
    QHBoxLayout,
    QLineEdit,
    QMenu,
    QPushButton,
    QSpinBox,
    QWidget,
)

from ...core.plugin import Plugin, PluginContext, SettingField
from ...ui.theme import Colors
from ...ui.widgets import Tile
from .controller import AsyncRunner, ObsController

log = logging.getLogger(__name__)


class ObsPlugin(Plugin):
    id = "obs"
    name = "OBS"
    icon = "broadcast"
    priority = 20

    _state_ready = Signal(dict)
    _action_finished = Signal(bool, str)

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._runner = AsyncRunner()
        self._controller = ObsController(
            host=ctx.config.get("host", default="127.0.0.1"),
            port=ctx.config.get("port", default=4455),
            password=ctx.config.get("password", default=""),
        )
        self._state: dict = {"connected": False}
        self._notice = ""
        self._state_ready.connect(self._apply_state)
        self._action_finished.connect(self._show_action_result)

        self._timer = QTimer(self)
        self._timer.timeout.connect(self._poll)
        self._timer.start(2000)
        self._notice_timer = QTimer(self)
        self._notice_timer.setSingleShot(True)
        self._notice_timer.timeout.connect(self._clear_notice)
        self._poll()

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "host",
                "Host",
                "text",
                "OBS WebSocket server host.",
                default="127.0.0.1",
                placeholder="127.0.0.1",
            ),
            SettingField(
                "port",
                "Port",
                "int",
                "OBS WebSocket port.",
                minimum=1,
                maximum=65535,
                step=1,
                default=4455,
            ),
            SettingField(
                "password",
                "Password",
                "password",
                "OBS WebSocket authentication password.",
                default="",
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        host = str(values.get("host", self._controller.host or "127.0.0.1"))
        port = int(values.get("port", self._controller.port or 4455))
        password = str(values.get("password", self._controller.password))
        self._controller.update_connection_settings(host, port, password)
        self._poll()

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("OBS").subtitle("Connecting...")
        tile.action("key", "Set WebSocket password", self._set_password)
        tile.action("power", "Launch OBS", self._launch_obs)

        controls = QWidget()
        row = QHBoxLayout(controls)
        row.setContentsMargins(0, 2, 0, 0)
        row.setSpacing(6)

        self._rec_btn = QPushButton("Start Rec")
        self._pause_btn = QPushButton("Pause")
        self._stream_btn = QPushButton("Start Stream")
        for btn in (self._rec_btn, self._pause_btn, self._stream_btn):
            btn.setObjectName("ActionButton")
            btn.setFixedHeight(24)
            btn.setStyleSheet("padding: 0 10px; font-size: 11px;")
            btn.setCursor(Qt.CursorShape.PointingHandCursor)

        self._rec_btn.clicked.connect(self._toggle_record)
        self._pause_btn.clicked.connect(self._toggle_record_pause)
        self._stream_btn.clicked.connect(self._toggle_stream)
        self._pause_btn.setEnabled(False)

        row.addWidget(self._rec_btn, 1)
        row.addWidget(self._pause_btn, 1)
        row.addWidget(self._stream_btn, 1)
        tile.add_detail_widget(controls)

        self._tile = tile
        return tile

    def header_text(self) -> tuple[str, str]:
        if not self._state.get("connected"):
            return ("OBS off", "muted")
        if self._state.get("recording") and self._state.get("streaming"):
            return ("LIVE", "danger")
        if self._state.get("recording"):
            return ("REC", "danger")
        if self._state.get("streaming"):
            return ("LIVE", "danger")
        return ("OBS", "success")

    def header_controls(self) -> list:
        if not self._state.get("connected"):
            return []
        recording = bool(self._state.get("recording"))
        muted = self._state.get("muted")
        controls = []
        if muted is not None:
            controls.append((
                "mic-off" if muted else "mic",
                "Unmute mic" if muted else "Mute mic",
                self._toggle_mute,
                Colors.DANGER if muted else Colors.TEXT_SECONDARY,
            ))
        controls.append((
            "stop" if recording else "record",
            "Stop recording" if recording else "Start recording",
            self._toggle_record,
            Colors.DANGER,
        ))
        return controls

    def _toggle_mute(self) -> None:
        if not self._state.get("connected"):
            return
        self._submit_action(self._controller.toggle_mute(), "Mute")

    def primary_action(self) -> None:
        self._toggle_record()

    def menu(self) -> QMenu | None:
        m = QMenu()
        if not self._state.get("connected"):
            m.addAction("Launch OBS", self._launch_obs)
        m.addAction("Set Password...", self._set_password)
        m.addAction("Reconnect", self._poll)
        return m

    def dispose(self) -> None:
        self._timer.stop()
        self._runner.close()

    def _poll(self) -> None:
        async def _fetch():
            state = await self._controller.get_state()
            self._state_ready.emit(state)

        self._runner.submit(_fetch())

    def _apply_state(self, state: dict) -> None:
        self._state = state
        if self._tile is None:
            return

        if not state.get("connected"):
            self._tile.title("OBS offline")
            raw_err = str(state.get("error") or "")
            if not raw_err or "1225" in raw_err or "refused" in raw_err.lower() or "connect call failed" in raw_err.lower():
                subtitle = "OBS not running · WebSocket :4455"
            elif "auth" in raw_err.lower() or "password" in raw_err.lower():
                subtitle = "Authentication failed · Click key to set password"
            else:
                log.debug("OBS connection error: %s", raw_err)
                subtitle = "Connection failed · Check OBS WebSocket"
            self._tile.set_status("muted")
            self._rec_btn.setText("Start Rec")
            self._pause_btn.setText("Pause")
            self._pause_btn.setEnabled(False)
            self._stream_btn.setText("Start Stream")
        else:
            recording = bool(state.get("recording"))
            paused = bool(state.get("paused"))
            streaming = bool(state.get("streaming"))
            bits: list[str] = []
            if recording:
                bits.append("REC (PAUSED)" if paused else "REC")
            if streaming:
                bits.append("LIVE")
            scene = state.get("scene") or ""
            if scene:
                bits.append(scene)
            subtitle = "  ·  ".join(bits) if bits else "Idle"
            self._tile.title("OBS connected")
            self._tile.set_status(
                "danger"
                if recording or streaming
                else "success"
            )
            self._rec_btn.setText("Stop Rec" if recording else "Start Rec")
            self._pause_btn.setText("Resume" if paused else "Pause")
            self._pause_btn.setEnabled(recording)
            self._stream_btn.setText("Stop Stream" if streaming else "Start Stream")
        if self._notice:
            subtitle = f"{subtitle}  ·  {self._notice}"
        self._tile.subtitle(subtitle)
        self.header_changed.emit()

    def _set_password(self) -> None:
        dlg = QDialog(self._tile.window() if self._tile is not None else None)
        dlg.setWindowTitle("OBS WebSocket Settings")
        dlg.setWindowFlags(
            dlg.windowFlags() | Qt.WindowType.WindowStaysOnTopHint
        )
        dlg.setMinimumWidth(300)

        layout = QFormLayout(dlg)
        host_edit = QLineEdit(self._controller.host or "127.0.0.1")
        port_spin = QSpinBox()
        port_spin.setRange(1, 65535)
        port_spin.setValue(int(self._controller.port or 4455))
        pwd_edit = QLineEdit(self._controller.password)
        pwd_edit.setEchoMode(QLineEdit.EchoMode.Password)

        layout.addRow("Host:", host_edit)
        layout.addRow("Port:", port_spin)
        layout.addRow("Password:", pwd_edit)

        buttons = QDialogButtonBox(
            QDialogButtonBox.StandardButton.Ok | QDialogButtonBox.StandardButton.Cancel
        )
        buttons.accepted.connect(dlg.accept)
        buttons.rejected.connect(dlg.reject)
        layout.addRow(buttons)

        if self._tile is not None:
            screen = self._tile.screen()
            if screen is not None:
                dlg.adjustSize()
                center = screen.availableGeometry().center()
                dlg.move(center.x() - dlg.width() // 2, center.y() - dlg.height() // 2)

        if dlg.exec() != QDialog.DialogCode.Accepted:
            return

        host = host_edit.text().strip() or "127.0.0.1"
        port = port_spin.value()
        pwd = pwd_edit.text()

        self._controller.update_connection_settings(host, port, pwd)
        self.ctx.config.set("host", value=host)
        self.ctx.config.set("port", value=port)
        self.ctx.config.set("password", value=pwd)
        self._poll()

    def _launch_obs(self) -> None:
        ok, msg = self._controller.launch_obs()
        self._show_action_result(ok, msg)

    def _toggle_record(self) -> None:
        if not self._state.get("connected"):
            self._show_action_result(False, "OBS is not running")
            return
        self._submit_action(self._controller.toggle_record(), "Record")

    def _toggle_record_pause(self) -> None:
        if not self._state.get("connected"):
            self._show_action_result(False, "OBS is not running")
            return
        self._submit_action(self._controller.toggle_record_pause(), "Record pause")

    def _toggle_stream(self) -> None:
        if not self._state.get("connected"):
            self._show_action_result(False, "OBS is not running")
            return
        self._submit_action(self._controller.toggle_stream(), "Stream")

    def _submit_action(self, coroutine, label: str) -> None:
        future = self._runner.submit(coroutine)

        def _finished(result) -> None:
            try:
                result.result()
            except Exception as exc:
                self._action_finished.emit(False, f"{label} failed: {exc}")
            else:
                self._action_finished.emit(True, f"{label} command sent")

        future.add_done_callback(_finished)

    def _show_action_result(self, _success: bool, message: str) -> None:
        self._notice = message
        self._notice_timer.start(7000)
        self._apply_state(self._state)
        self._poll()

    def _clear_notice(self) -> None:
        self._notice = ""
        self._apply_state(self._state)
