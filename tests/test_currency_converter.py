import unittest
from decimal import Decimal

from powerdock.plugins.currency.converter import (
    format_conversion,
    format_converted_value,
    parse_currencies,
    parse_rate,
)


class CurrencyConverterTests(unittest.TestCase):
    def test_format_conversion_and_copied_value(self):
        display = format_conversion(1250, "USD", "BDT", 121.23)
        copied = format_converted_value(1250, "BDT", 121.23)

        self.assertEqual(display, "1,250.0 USD → 151,537.5 BDT")
        self.assertEqual(copied, "151,537.5 BDT")

    def test_conversion_is_limited_to_one_decimal_place(self):
        display = format_conversion(0.001, "BTC", "ETH", 0.05)

        self.assertEqual(display, "0.0 BTC → 0.0 ETH")

    def test_rounding_avoids_float_artifacts(self):
        display = format_converted_value(
            Decimal("0.3"), "BDT", Decimal("34916.000000000003")
        )

        self.assertEqual(display, "10,474.8 BDT")

    def test_parse_rate_rejects_missing_or_invalid_values(self):
        with self.assertRaisesRegex(ValueError, "missing EUR"):
            parse_rate({"base": "USD", "quote": "USD", "rate": 1}, "USD", "EUR")
        with self.assertRaisesRegex(ValueError, "invalid"):
            parse_rate(
                {"base": "USD", "quote": "EUR", "rate": float("inf")},
                "USD",
                "EUR",
            )

    def test_parse_rate_returns_numeric_exchange_rate(self):
        self.assertEqual(
            parse_rate(
                {"base": "USD", "quote": "BDT", "rate": 121.23}, "USD", "BDT"
            ),
            Decimal("121.23"),
        )

    def test_parse_currency_list_uses_api_data_for_fiat_and_crypto(self):
        currencies = parse_currencies(
            [
                {"iso_code": "BDT", "name": "Bangladeshi Taka", "type": "currency"},
                {"iso_code": "BTC", "name": "Bitcoin", "type": "crypto"},
                {"iso_code": "ETH", "name": "Ethereum", "type": "crypto"},
                {"iso_code": "XAU", "name": "Gold", "type": "metal"},
            ]
        )

        self.assertEqual(currencies["BDT"], "Bangladeshi Taka")
        self.assertEqual(currencies["BTC"], "Bitcoin")
        self.assertEqual(currencies["ETH"], "Ethereum")


if __name__ == "__main__":
    unittest.main()
