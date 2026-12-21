from __future__ import annotations

import logging
import re
import threading
from decimal import Decimal, InvalidOperation

import requests
from PySide6.QtCore import QRegularExpression, QTimer, Signal
from PySide6.QtGui import QGuiApplication, QRegularExpressionValidator
from PySide6.QtWidgets import (
    QComboBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMenu,
    QWidget,
)

from ...core.plugin import Plugin, PluginContext, SettingField
from ...ui.widgets import ActionButton, SearchableComboBox, Tile
from .converter import format_conversion, format_converted_value, parse_currencies, parse_rate

log = logging.getLogger(__name__)

CURRENCY_API_URL = "https://api.frankfurter.dev/v2"
CURRENCY_LIST_URL = f"{CURRENCY_API_URL}/currencies"
_CURRENCY_CODE = re.compile(r"[a-z0-9]+", re.IGNORECASE)


class CurrencyPlugin(Plugin):
    id = "currency"
    name = "Currency"
    icon = "globe"
    priority = 20

    _rate_ready = Signal(int, object, str)
    _currency_list_ready = Signal(object, str)

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._source = self._configured_currency("from")
        self._target = self._configured_currency("to")
        self._amount = self._configured_amount()
        self._refresh_minutes = float(
            self.ctx.config.get("refresh_interval_minutes", default=15)
        )
        self._currencies: dict[str, str] = {}
        self._currency_list_error = ""
        self._rate: Decimal | None = None
        self._rate_error = ""
        self._request_id = 0
        self._result = ""
        self._copy_value = ""
        self._amount_input: QLineEdit | None = None
        self._source_combo: QComboBox | None = None
        self._target_combo: QComboBox | None = None
        self._copy_action: ActionButton | None = None
        self._rate_ready.connect(self._apply_rate)
        self._currency_list_ready.connect(self._apply_currency_list)

        self._refresh_timer = QTimer(self)
        self._refresh_timer.timeout.connect(self._request_rate)
        self._refresh_timer.start(int(self._refresh_minutes * 60 * 1000))
        self._load_currencies()
        self._request_rate()

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "from",
                "Source currency",
                "text",
                "ISO currency code for the amount source.",
                default="",
                placeholder="USD",
            ),
            SettingField(
                "to",
                "Target currency",
                "text",
                "ISO currency code for the conversion target.",
                default="",
                placeholder="EUR",
            ),
            SettingField(
                "refresh_interval_minutes",
                "Refresh interval",
                "int",
                "How often to fetch exchange rates.",
                minimum=1,
                maximum=1440,
                step=1,
                default=15,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        if "from" in values or "to" in values:
            self._source = str(values.get("from", self._source)).strip().upper()
            self._target = str(values.get("to", self._target)).strip().upper()
            if (
                self._source_combo is not None
                and self._target_combo is not None
            ):
                self._populate_combo(self._source_combo, self._source)
                self._populate_combo(self._target_combo, self._target)
                self._source = self._source_combo.currentData() or ""
                self._target = self._target_combo.currentData() or ""
            self._request_rate()
        if "refresh_interval_minutes" in values:
            self._set_refresh_interval(
                float(values["refresh_interval_minutes"])
            )

    def _set_refresh_interval(self, minutes: float) -> None:
        self._refresh_minutes = max(1.0, minutes)
        self._refresh_timer.stop()
        self._refresh_timer.start(int(self._refresh_minutes * 60 * 1000))

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("Currency converter")
        tile.action("refresh", "Refresh currencies and rate", self._refresh_data)
        self._copy_action = tile.action(
            "copy", "Copy converted value", self._copy_conversion
        )
        self._copy_action.setEnabled(False)

        controls = QWidget()
        controls_layout = QHBoxLayout(controls)
        controls_layout.setContentsMargins(0, 2, 0, 0)
        controls_layout.setSpacing(6)

        self._amount_input = QLineEdit()
        self._amount_input.setFixedWidth(88)
        self._amount_input.setPlaceholderText("Amount")
        self._amount_input.setValidator(
            QRegularExpressionValidator(
                QRegularExpression(r"[0-9]*(?:\.[0-9]{0,12})?"),
                self._amount_input,
            )
        )
        if self._amount is not None:
            amount_text = format(self._amount, "f")
            if "." in amount_text:
                amount_text = amount_text.rstrip("0").rstrip(".")
            self._amount_input.setText(amount_text)
        self._amount_input.setToolTip("Amount to convert")

        self._source_combo = self._currency_combo(self._source)
        self._target_combo = self._currency_combo(self._target)
        self._source_combo.currentIndexChanged.connect(self._source_changed)
        self._target_combo.currentIndexChanged.connect(self._target_changed)
        self._amount_input.textChanged.connect(self._amount_changed)

        arrow = QLabel("to")
        arrow.setObjectName("TileSubtitle")
        controls_layout.addWidget(self._amount_input)
        controls_layout.addWidget(self._source_combo, 1)
        controls_layout.addWidget(arrow)
        controls_layout.addWidget(self._target_combo, 1)
        tile.add_detail_widget(controls)
        self._tile = tile
        self._update_tooltip()
        self._update_conversion()
        return tile

    def header_text(self) -> tuple[str, str]:
        if self._rate is not None and self._amount is not None:
            return ("FX", "success")
        return ("FX", "warning")

    def header_currency(self) -> str:
        if self._result:
            return self._copy_value
        if not self._source and not self._target and self._amount is None:
            return ""
        if self._currency_list_error and not self._currencies:
            return "Currencies unavailable"
        if not self._source or not self._target:
            return "Select currencies"
        if self._amount is None:
            return "Enter amount"
        state = "rate unavailable" if self._rate_error else "loading rate"
        return f"{self._source} → {self._target} · {state}"

    def header_currency_value(self) -> str:
        return self._copy_value

    def menu(self) -> QMenu | None:
        menu = QMenu()
        menu.addAction("Refresh currencies and rate", self._refresh_data)
        return menu

    def dispose(self) -> None:
        self._refresh_timer.stop()

    def _configured_currency(self, key: str) -> str:
        value = self.ctx.config.get(key)
        if value is None or value == "":
            return ""
        if isinstance(value, str) and _CURRENCY_CODE.fullmatch(value):
            return value.upper()
        log.warning("invalid currency.%s value %r; leaving it unselected", key, value)
        return ""

    def _configured_amount(self) -> Decimal | None:
        value = self.ctx.config.get("amount")
        if value is None or value == "":
            return None
        if isinstance(value, bool) or not isinstance(
            value, (int, float, str, Decimal)
        ):
            log.warning("invalid currency.amount value %r; leaving it empty", value)
            return None
        try:
            amount = Decimal(str(value))
        except (InvalidOperation, ValueError):
            log.warning("invalid currency.amount value %r; leaving it empty", value)
            return None
        if not amount.is_finite() or amount < 0:
            log.warning("invalid currency.amount value %r; leaving it empty", value)
            return None
        return amount

    def _currency_combo(self, selected: str) -> QComboBox:
        combo = SearchableComboBox()
        combo.setStyleSheet(
            "QComboBox { background: rgba(255,255,255,0.06); border: 1px solid rgba(255,255,255,0.10);"
            " border-radius: 6px; padding: 3px 6px; font-size: 11px; min-width: 72px; }"
            "QComboBox::drop-down { border: none; width: 18px; }"
            "QComboBox QAbstractItemView { background: #14171f; border: 1px solid rgba(255,255,255,0.12);"
            " selection-background-color: rgba(255,255,255,0.12); }"
        )
        self._populate_combo(combo, selected)
        return combo

    def _populate_combo(self, combo: QComboBox, selected: str) -> None:
        combo.blockSignals(True)
        combo.clear()
        combo.addItem("Select currency", "")
        for code, name in sorted(self._currencies.items()):
            label = f"{code} · {name}" if name else code
            combo.addItem(label, code)
        index = combo.findData(selected) if selected else -1
        combo.setCurrentIndex(index if index >= 0 else 0)
        combo.setEnabled(bool(self._currencies))
        combo.blockSignals(False)

    def _load_currencies(self) -> None:
        def fetch() -> None:
            try:
                response = requests.get(
                    CURRENCY_LIST_URL, timeout=(3, 10)
                )
                response.raise_for_status()
                currencies = parse_currencies(response.json())
            except (requests.RequestException, ValueError) as exc:
                log.warning("currency list lookup failed: %s", exc)
                self._currency_list_ready.emit({}, str(exc))
            else:
                self._currency_list_ready.emit(currencies, "")

        threading.Thread(target=fetch, daemon=True, name="currency-list").start()

    def _apply_currency_list(self, currencies: object, error: str) -> None:
        if isinstance(currencies, dict):
            self._currencies = currencies
        self._currency_list_error = error
        self._update_tooltip()
        if self._source and self._source not in self._currencies:
            log.warning(
                "configured source currency %s is not in the live list", self._source
            )
            self._source = ""
        if self._target and self._target not in self._currencies:
            log.warning(
                "configured target currency %s is not in the live list", self._target
            )
            self._target = ""
        if self._source_combo is not None and self._target_combo is not None:
            source, target = self._source, self._target
            self._populate_combo(self._source_combo, source)
            self._populate_combo(self._target_combo, target)
            self._source = self._source_combo.currentData() or ""
            self._target = self._target_combo.currentData() or ""
        if self._source and self._target:
            self._request_rate()
        else:
            self._update_conversion()

    def _source_changed(self) -> None:
        if self._source_combo is None:
            return
        self._source = self._source_combo.currentData() or ""
        self.ctx.config.set("from", self._source)
        self._request_rate()

    def _target_changed(self) -> None:
        if self._target_combo is None:
            return
        self._target = self._target_combo.currentData() or ""
        self.ctx.config.set("to", self._target)
        self._request_rate()

    def _amount_changed(self, text: str) -> None:
        if not text:
            self._amount = None
            self.ctx.config.set("amount", "")
        else:
            try:
                amount = Decimal(text)
            except InvalidOperation:
                self._amount = None
                self.ctx.config.set("amount", "")
            else:
                if amount.is_finite() and amount >= 0:
                    self._amount = amount
                    self.ctx.config.set("amount", str(amount))
                else:
                    self._amount = None
                    self.ctx.config.set("amount", "")
        self._update_conversion()

    def _refresh_data(self) -> None:
        self._load_currencies()
        self._request_rate()

    def _request_rate(self) -> None:
        self._request_id += 1
        request_id = self._request_id
        source, target = self._source, self._target
        if not source or not target:
            self._rate = None
            self._rate_error = ""
            self._update_conversion()
            return

        self._rate = None
        self._rate_error = ""
        self._update_conversion()

        def fetch() -> None:
            try:
                response = requests.get(
                    f"{CURRENCY_API_URL}/rate/{source.lower()}/{target.lower()}",
                    timeout=(3, 10),
                )
                response.raise_for_status()
                rate = parse_rate(response.json(), source, target)
            except (requests.RequestException, ValueError) as exc:
                log.warning(
                    "currency rate lookup failed (%s to %s): %s", source, target, exc
                )
                self._rate_ready.emit(request_id, None, str(exc))
            else:
                self._rate_ready.emit(request_id, rate, "")

        threading.Thread(target=fetch, daemon=True, name="currency-rate").start()

    def _apply_rate(self, request_id: int, rate: object, error: str) -> None:
        if request_id != self._request_id:
            return
        self._rate = rate if isinstance(rate, Decimal) else None
        self._rate_error = error
        self._update_tooltip()
        self._update_conversion()

    def _update_tooltip(self) -> None:
        if self._tile is None:
            return
        if self._currency_list_error:
            tooltip = f"Currency list lookup failed: {self._currency_list_error}"
        elif self._rate_error:
            tooltip = f"Exchange rate lookup failed: {self._rate_error}"
        else:
            tooltip = "Exchange rates from Frankfurter"
        self._tile.setToolTip(tooltip)

    def _update_conversion(self) -> None:
        if self._rate is not None and self._amount is not None:
            self._result = format_conversion(
                self._amount, self._source, self._target, self._rate
            )
            self._copy_value = format_converted_value(
                self._amount, self._target, self._rate
            )
            subtitle = self._result
        else:
            self._result = ""
            self._copy_value = ""
            if self._currency_list_error and not self._currencies:
                subtitle = "Currency list unavailable"
            elif not self._source or not self._target:
                subtitle = "Select source and target currencies"
            elif self._amount is None:
                subtitle = "Enter an amount"
            elif self._rate_error:
                subtitle = "Exchange rate unavailable"
            else:
                subtitle = "Loading exchange rate..."
        if self._tile is not None:
            self._tile.subtitle(subtitle)
            self._tile.set_status("success" if self._result else "warning")
        if self._copy_action is not None:
            self._copy_action.setEnabled(bool(self._copy_value))
        self.header_changed.emit()

    def _copy_conversion(self) -> None:
        if self._copy_value:
            QGuiApplication.clipboard().setText(self._copy_value)
