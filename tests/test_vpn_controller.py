import unittest
from unittest.mock import Mock, call, patch

import requests

from pyrodock.plugins.vpn.controller import VpnController


class VpnControllerTests(unittest.TestCase):
    @patch("pyrodock.plugins.vpn.controller.requests.get")
    def test_public_ip_falls_back_to_cloudflare_trace(self, get):
        failed_response = Mock()
        failed_response.raise_for_status.side_effect = requests.ConnectionError(
            "ipify unavailable"
        )
        cloudflare_response = Mock()
        cloudflare_response.text = "fl=abc\nip=2001:db8::1\n"
        get.side_effect = [failed_response, cloudflare_response]

        address = VpnController().get_public_ip()

        self.assertEqual(address, "2001:db8::1")
        self.assertEqual(
            [entry.args[0] for entry in get.call_args_list],
            [
                "https://api64.ipify.org?format=json",
                "https://www.cloudflare.com/cdn-cgi/trace",
            ],
        )

    @patch("pyrodock.plugins.vpn.controller.requests.get")
    def test_public_ip_reports_failure_when_all_sources_fail(self, get):
        get.side_effect = requests.ConnectionError("offline")

        with self.assertRaisesRegex(RuntimeError, "All public IP sources failed"):
            VpnController().get_public_ip()

        self.assertEqual(get.call_count, 4)


if __name__ == "__main__":
    unittest.main()
