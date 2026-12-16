import json
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from pyrodock.plugins.gpu.monitor import GpuMonitor
from pyrodock.plugins.gpu.plugin import (
    _normalized_mode,
    _page_snapshot,
    _selected_temperature,
)


class GpuMonitorTests(unittest.TestCase):
    def test_snapshot_uses_nvml_when_it_covers_all_windows_adapters(self):
        nvml_module = SimpleNamespace(
            nvmlInit=lambda: None,
            nvmlDeviceGetCount=lambda: 1,
        )
        windows_payload = {
            "engines": [{
                "Name": "pid_0_luid_0x00000000_0x00000001_engtype_3D",
                "UtilizationPercentage": 14,
            }],
            "memory": [{
                "Name": "luid_0x00000000_0x00000001_phys_0",
                "DedicatedUsage": 1024**3,
                "SharedUsage": 0,
            }],
            "controllers": [{
                "Name": "NVIDIA GPU",
                "PNPDeviceID": r"PCI\VEN_10DE&DEV_2504",
            }],
        }
        nvml_snapshot = [{
            "index": 0,
            "name": "NVIDIA GPU",
            "vram_used_mb": 1024,
            "vram_total_mb": 4096,
            "gpu_percent": 14,
            "temperature_c": 60,
        }]

        with patch.dict(sys.modules, {"pynvml": nvml_module}):
            monitor = GpuMonitor()
        monitor._windows_backend = True
        with (
            patch(
                "pyrodock.plugins.gpu.monitor.subprocess.run",
                return_value=SimpleNamespace(stdout=json.dumps(windows_payload)),
            ),
            patch.object(
                monitor, "_nvml_snapshot", return_value=nvml_snapshot
            ) as nvml_reader,
        ):
            snapshots = monitor.snapshot()

        self.assertEqual(snapshots, nvml_snapshot)
        nvml_reader.assert_called_once_with()

    def test_windows_counters_are_grouped_by_adapter_luid(self):
        snapshots = GpuMonitor._parse_windows_counters({
            "engines": [
                {
                    "Name": "pid_0_luid_0x00000000_0x00000001_phys_0_eng_0_engtype_3D",
                    "UtilizationPercentage": 32.5,
                },
                {
                    "Name": "pid_0_luid_0x00000000_0x00000001_phys_0_eng_1_engtype_Copy",
                    "UtilizationPercentage": 80,
                },
                {
                    "Name": "pid_0_luid_0x00000000_0x00000002_phys_0_eng_0_engtype_3D",
                    "UtilizationPercentage": 21,
                },
                {
                    "Name": "pid_0_luid_0x00000000_0x00000003_phys_0_eng_0_engtype_3D",
                    "UtilizationPercentage": 0,
                },
            ],
            "memory": [
                {
                    "Name": "luid_0x00000000_0x00000001_phys_0",
                    "DedicatedUsage": 1024**3,
                    "SharedUsage": 64 * 1024**2,
                },
                {
                    "Name": "luid_0x00000000_0x00000002_phys_0",
                    "DedicatedUsage": 512 * 1024**2,
                    "SharedUsage": 0,
                },
                {
                    "Name": "luid_0x00000000_0x00000003_phys_0",
                    "DedicatedUsage": 0,
                    "SharedUsage": 8192,
                },
            ],
        })

        self.assertEqual(len(snapshots), 2)
        self.assertEqual(snapshots[0]["gpu_percent"], 100)
        self.assertEqual(snapshots[0]["vram_used_mb"], 1088)
        self.assertEqual(snapshots[0]["vram_total_mb"], 0)
        self.assertEqual(snapshots[1]["gpu_percent"], 21)

    def test_windows_counter_single_item_objects_are_supported(self):
        snapshots = GpuMonitor._parse_windows_counters({
            "engines": {
                "Name": "luid_0x00000000_0x00000001_engtype_3D",
                "UtilizationPercentage": 14,
            },
            "memory": None,
        })

        self.assertEqual(len(snapshots), 1)
        self.assertEqual(snapshots[0]["gpu_percent"], 14)

    def test_windows_counter_names_single_physical_adapter(self):
        payload = {
            "engines": [{
                "Name": "luid_0x00000000_0x00000001_engtype_3D",
                "UtilizationPercentage": 14,
            }],
            "memory": [{
                "Name": "luid_0x00000000_0x00000001_phys_0",
                "DedicatedUsage": 1024**3,
                "SharedUsage": 0,
            }],
            "controllers": [{
                "Name": "NVIDIA GeForce RTX 3060",
                "PNPDeviceID": r"PCI\VEN_10DE&DEV_2504",
            }],
        }
        with patch(
            "pyrodock.plugins.gpu.monitor.subprocess.run",
            return_value=SimpleNamespace(stdout=json.dumps(payload)),
        ):
            monitor = GpuMonitor()
            snapshots = monitor._windows_snapshot()

        self.assertEqual(snapshots[0]["name"], "NVIDIA GeForce RTX 3060")

    def test_snapshot_and_merge_include_supported_gpu_temperatures(self):
        class FakeNvml:
            NVML_TEMPERATURE_GPU = 0
            NVML_ERROR_NOT_SUPPORTED = 3

            class NVMLError(Exception):
                def __init__(self, value):
                    super().__init__(value)
                    self.value = value

            @staticmethod
            def nvmlInit():
                pass

            @staticmethod
            def nvmlDeviceGetCount():
                return 3

            @staticmethod
            def nvmlDeviceGetHandleByIndex(index):
                return index

            @staticmethod
            def nvmlDeviceGetMemoryInfo(handle):
                return SimpleNamespace(used=1024**3, total=4 * 1024**3)

            @staticmethod
            def nvmlDeviceGetUtilizationRates(handle):
                return SimpleNamespace(gpu=20)

            @staticmethod
            def nvmlDeviceGetTemperature(handle, sensor):
                if handle == 1:
                    raise FakeNvml.NVMLError(FakeNvml.NVML_ERROR_NOT_SUPPORTED)
                return 60 + handle * 5

            @staticmethod
            def nvmlDeviceGetName(handle):
                return f"GPU {handle}"

        with patch.dict(sys.modules, {"pynvml": FakeNvml}):
            monitor = GpuMonitor()
            monitor._windows_backend = False
            snapshots = monitor.snapshot()
            merged = monitor.merged(snapshots)

        self.assertEqual(
            [snapshot["temperature_c"] for snapshot in snapshots],
            [60, None, 70],
        )
        self.assertIsNotNone(merged)
        self.assertEqual(merged["temperature_c"], 70)

    def test_selected_mode_returns_only_the_selected_gpu_temperature(self):
        snapshots = [
            {"temperature_c": 52},
            {"temperature_c": 71},
        ]

        self.assertEqual(_selected_temperature(snapshots, 1), 71)
        self.assertEqual(_selected_temperature(snapshots, 0), 52)

    def test_merged_mode_uses_hottest_reported_temperature(self):
        snapshots = [
            {"temperature_c": 52},
            {"temperature_c": None},
            {"temperature_c": 71},
        ]

        self.assertEqual(_selected_temperature(snapshots, "merged"), 71)

    def test_unavailable_selected_temperature_remains_none(self):
        self.assertIsNone(_selected_temperature([{"temperature_c": None}], 0))

    def test_summary_and_single_gpu_pages_select_pill_data(self):
        snapshots = [
            {"name": "GPU 0", "gpu_percent": 20},
            {"name": "GPU 1", "gpu_percent": 60},
        ]
        summary = {"gpu_percent": 40}

        self.assertIs(_page_snapshot(snapshots, summary, "merged"), summary)
        self.assertIs(_page_snapshot(snapshots, summary, 1), snapshots[1])

    def test_missing_gpu_page_falls_back_to_summary(self):
        snapshots = [{"name": "GPU 0"}]
        summary = {"gpu_percent": 10}
        mode = _normalized_mode(1, snapshots)

        self.assertEqual(mode, "merged")
        self.assertIs(_page_snapshot(snapshots, summary, mode), summary)

    def test_single_gpu_still_has_a_specific_gpu_page(self):
        snapshots = [{"name": "RTX 3060"}]

        self.assertEqual(_normalized_mode(0, snapshots), 0)
        self.assertIs(
            _page_snapshot(snapshots, {"name": "summary"}, 0),
            snapshots[0],
        )


if __name__ == "__main__":
    unittest.main()
