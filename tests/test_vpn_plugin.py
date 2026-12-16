import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

from powerdock.plugins.vpn.plugin import VpnPlugin


class VpnPluginTests(unittest.TestCase):
    @staticmethod
    def make_plugin(profile, status):
        plugin = VpnPlugin.__new__(VpnPlugin)
        plugin._profile_combo = SimpleNamespace(currentData=lambda: profile)
        plugin._status = status
        plugin._active_ovpn_profile = ""
        plugin._controller = SimpleNamespace(
            warp_connect=Mock(),
            warp_disconnect=Mock(),
            openvpn_connect=Mock(),
            openvpn_disconnect_all=Mock(),
        )
        return plugin

    def test_primary_action_connects_selected_warp_profile(self):
        plugin = self.make_plugin(("warp", ""), {"warp": "Disconnected"})

        with patch.object(VpnPlugin, "_run_async") as run_async:
            plugin.primary_action()

        run_async.assert_called_once_with(
            plugin._controller.warp_connect,
            "WARP connect requested",
        )

    def test_primary_action_connects_selected_openvpn_profile(self):
        plugin = self.make_plugin(
            ("ovpn", "Work"), {"openvpn": "Disconnected"}
        )

        with patch.object(VpnPlugin, "_run_async") as run_async:
            plugin.primary_action()
            run_async.call_args.args[0]()

        self.assertEqual(plugin._active_ovpn_profile, "Work")
        plugin._controller.openvpn_connect.assert_called_once_with("Work")

    def test_primary_action_disconnects_selected_warp_profile(self):
        plugin = self.make_plugin(("warp", ""), {"warp": "Connected"})

        with patch.object(VpnPlugin, "_run_async") as run_async:
            plugin.primary_action()

        run_async.assert_called_once_with(
            plugin._controller.warp_disconnect,
            "WARP disconnect requested",
        )

    def test_primary_action_disconnects_only_the_selected_connected_service(self):
        plugin = self.make_plugin(
            ("ovpn", "Work"),
            {"warp": "Connected", "openvpn": "Connected", "openvpn_profile": "Work"},
        )

        with patch.object(VpnPlugin, "_run_async") as run_async:
            plugin.primary_action()

        run_async.assert_called_once_with(
            plugin._controller.openvpn_disconnect_all,
            "OpenVPN disconnect requested",
        )


if __name__ == "__main__":
    unittest.main()
