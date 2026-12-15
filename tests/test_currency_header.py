import unittest
from decimal import Decimal
from types import SimpleNamespace

from powerdock.plugins.currency.plugin import CurrencyPlugin


class CurrencyHeaderTests(unittest.TestCase):
    def test_header_is_empty_when_no_conversion_values_are_configured(self):
        plugin = SimpleNamespace(
            _result="",
            _source="",
            _target="",
            _amount=None,
            _currency_list_error="",
            _currencies={},
        )

        self.assertEqual(CurrencyPlugin.header_currency(plugin), "")

    def test_header_keeps_setup_status_when_a_value_is_configured(self):
        plugin = SimpleNamespace(
            _result="",
            _source="USD",
            _target="",
            _amount=Decimal("10"),
            _currency_list_error="",
            _currencies={},
        )

        self.assertEqual(
            CurrencyPlugin.header_currency(plugin), "Select currencies"
        )


if __name__ == "__main__":
    unittest.main()
