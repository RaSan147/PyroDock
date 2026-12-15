from __future__ import annotations

import re
from decimal import Decimal, ROUND_HALF_UP
from typing import Any


_CURRENCY_CODE = re.compile(r"[a-z0-9]+", re.IGNORECASE)


def parse_currencies(payload: Any) -> dict[str, str]:
    if not isinstance(payload, list):
        raise ValueError("Currency-list response must be an array")

    currencies: dict[str, str] = {}
    for item in payload:
        if not isinstance(item, dict) or item.get("type") not in {"currency", "crypto"}:
            continue
        code = item.get("iso_code")
        name = item.get("name")
        if not isinstance(code, str) or not _CURRENCY_CODE.fullmatch(code):
            continue
        if not isinstance(name, str):
            raise ValueError(f"Currency name for {code} must be a string")
        currencies[code.upper()] = name
    if not currencies:
        raise ValueError("Currency-list response contains no currencies")
    return currencies


def parse_rate(payload: Any, source: str, target: str) -> Decimal:
    if not isinstance(payload, dict):
        raise ValueError("Exchange-rate response must be an object")

    if str(payload.get("base", "")).upper() != source.upper():
        raise ValueError(f"Exchange-rate response has an unexpected base for {source}")
    if str(payload.get("quote", "")).upper() != target.upper():
        raise ValueError(f"Exchange-rate response is missing {target}")

    rate = payload.get("rate")
    if isinstance(rate, bool) or not isinstance(rate, (int, float, Decimal)):
        raise ValueError("Exchange-rate response is missing a numeric rate")
    decimal_rate = Decimal(str(rate))
    if not decimal_rate.is_finite() or decimal_rate <= 0:
        raise ValueError(f"Exchange rate for {target} is invalid")
    return decimal_rate


def _as_decimal(value: Decimal | float | int) -> Decimal:
    return value if isinstance(value, Decimal) else Decimal(str(value))


def _format_amount(value: Decimal | float | int) -> str:
    decimal_value = _as_decimal(value)
    if not decimal_value.is_finite():
        raise ValueError("Amount must be finite")
    rounded = decimal_value.quantize(Decimal("0.1"), rounding=ROUND_HALF_UP)
    return f"{rounded:,.1f}"


def format_conversion(
    amount: Decimal | float | int,
    source: str,
    target: str,
    rate: Decimal | float | int,
) -> str:
    converted = _as_decimal(amount) * _as_decimal(rate)
    return (
        f"{_format_amount(amount)} {source} → "
        f"{_format_amount(converted)} {target}"
    )


def format_converted_value(
    amount: Decimal | float | int,
    target: str,
    rate: Decimal | float | int,
) -> str:
    converted = _as_decimal(amount) * _as_decimal(rate)
    return f"{_format_amount(converted)} {target}"
