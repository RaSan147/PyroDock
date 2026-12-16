from __future__ import annotations

import math
import time


class SystemMonitor:
    """Thin psutil wrapper for CPU, RAM, and network throughput."""

    _NET_SMOOTHING_SECONDS = 3.0

    def __init__(self):
        self._available = False
        self._psutil = None
        self._prev_net = None
        self._prev_time = 0.0
        self._net_down_bps = 0.0
        self._net_up_bps = 0.0
        try:
            import psutil

            self._psutil = psutil
            psutil.cpu_percent(interval=None)
            self._prev_net = psutil.net_io_counters()
            self._prev_time = time.monotonic()
            self._available = True
        except Exception:
            self._psutil = None

    @property
    def available(self) -> bool:
        return self._available

    def snapshot(self) -> dict | None:
        if not self._available or self._psutil is None:
            return None
        p = self._psutil
        cpu_percent = int(round(p.cpu_percent(interval=None)))
        mem = p.virtual_memory()
        now = time.monotonic()
        net = p.net_io_counters()

        down_bps = 0.0
        up_bps = 0.0
        if self._prev_net is not None and net is not None:
            dt = max(0.1, now - self._prev_time)
            raw_down_bps = max(
                0.0, (net.bytes_recv - self._prev_net.bytes_recv) / dt
            )
            raw_up_bps = max(
                0.0, (net.bytes_sent - self._prev_net.bytes_sent) / dt
            )
            smoothing = 1.0 - math.exp(-dt / self._NET_SMOOTHING_SECONDS)
            self._net_down_bps += smoothing * (raw_down_bps - self._net_down_bps)
            self._net_up_bps += smoothing * (raw_up_bps - self._net_up_bps)
        self._prev_net = net
        self._prev_time = now

        return {
            "cpu_percent": cpu_percent,
            "ram_used_gb": mem.used / (1024 ** 3),
            "ram_total_gb": mem.total / (1024 ** 3),
            "ram_percent": float(mem.percent),
            "net_down_bps": self._net_down_bps,
            "net_up_bps": self._net_up_bps,
        }
