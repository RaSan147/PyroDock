from __future__ import annotations


class GpuMonitor:
    """Thin NVML wrapper. Safe to construct even if no NVIDIA GPU is present."""

    def __init__(self):
        self._available = False
        self._count = 0
        try:
            import pynvml
            pynvml.nvmlInit()
            self._pynvml = pynvml
            self._count = pynvml.nvmlDeviceGetCount()
            self._available = self._count > 0
        except Exception:
            self._pynvml = None

    @property
    def available(self) -> bool:
        return self._available

    def snapshot(self) -> list[dict]:
        if not self._available or self._pynvml is None:
            return []
        p = self._pynvml
        out = []
        for i in range(self._count):
            h = p.nvmlDeviceGetHandleByIndex(i)
            mem = p.nvmlDeviceGetMemoryInfo(h)
            util = p.nvmlDeviceGetUtilizationRates(h)
            try:
                temperature_c = p.nvmlDeviceGetTemperature(
                    h, p.NVML_TEMPERATURE_GPU
                )
            except p.NVMLError as exc:
                if exc.args != (p.NVML_ERROR_NOT_SUPPORTED,):
                    raise
                temperature_c = None
            out.append({
                "index": i,
                "name": p.nvmlDeviceGetName(h),
                "vram_used_mb": int(mem.used) // (1024 ** 2),
                "vram_total_mb": int(mem.total) // (1024 ** 2),
                "gpu_percent": int(util.gpu),
                "temperature_c": temperature_c,
            })
        return out

    def merged(self, snaps: list[dict] | None = None) -> dict | None:
        if snaps is None:
            snaps = self.snapshot()
        if not snaps:
            return None
        temperatures = [
            s["temperature_c"] for s in snaps if s["temperature_c"] is not None
        ]
        return {
            "vram_used_mb": sum(s["vram_used_mb"] for s in snaps),
            "vram_total_mb": sum(s["vram_total_mb"] for s in snaps),
            "gpu_percent": sum(s["gpu_percent"] for s in snaps) // len(snaps),
            "temperature_c": max(temperatures) if temperatures else None,
        }
