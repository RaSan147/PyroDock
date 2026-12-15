import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from powerdock.plugins.system.monitor import SystemMonitor
from powerdock.plugins.system.plugin import SystemPlugin


class SystemMonitorTests(unittest.TestCase):
    def test_system_header_contains_cpu_and_ram_without_network_rates(self):
        plugin = SimpleNamespace(
            _last_snap={
                "cpu_percent": 20,
                "ram_used_gb": 8.0,
                "ram_total_gb": 16.0,
                "net_down_bps": 1024,
                "net_up_bps": 2048,
            }
        )

        label, _ = SystemPlugin.header_text(plugin)

        self.assertEqual(
            label,
            "CPU \u200720% · RAM \u2007\u20078.0/\u2007\u200716G",
        )

    def test_network_rates_smooth_spikes_and_decay(self):
        counters = iter(
            [
                SimpleNamespace(bytes_recv=0, bytes_sent=0),
                SimpleNamespace(bytes_recv=2000, bytes_sent=1000),
                SimpleNamespace(bytes_recv=2000, bytes_sent=1000),
            ]
        )
        psutil = SimpleNamespace(
            cpu_percent=lambda interval=None: 0,
            net_io_counters=lambda: next(counters),
            virtual_memory=lambda: SimpleNamespace(used=0, total=1, percent=0),
        )

        with (
            patch.dict(sys.modules, {"psutil": psutil}),
            patch("powerdock.plugins.system.monitor.time.monotonic", side_effect=[0, 2, 4]),
        ):
            monitor = SystemMonitor()
            spike = monitor.snapshot()
            quiet = monitor.snapshot()

        self.assertIsNotNone(spike)
        self.assertIsNotNone(quiet)
        self.assertGreater(spike["net_down_bps"], 0)
        self.assertLess(spike["net_down_bps"], 1000)
        self.assertGreater(quiet["net_down_bps"], 0)
        self.assertLess(quiet["net_down_bps"], spike["net_down_bps"])
        self.assertGreater(quiet["net_up_bps"], 0)
        self.assertLess(quiet["net_up_bps"], spike["net_up_bps"])


if __name__ == "__main__":
    unittest.main()
