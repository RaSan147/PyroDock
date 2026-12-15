import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from powerdock.plugins.gpu.monitor import GpuMonitor


class GpuMonitorTests(unittest.TestCase):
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
            snapshots = monitor.snapshot()
            merged = monitor.merged(snapshots)

        self.assertEqual(
            [snapshot["temperature_c"] for snapshot in snapshots],
            [60, None, 70],
        )
        self.assertIsNotNone(merged)
        self.assertEqual(merged["temperature_c"], 70)


if __name__ == "__main__":
    unittest.main()
