from __future__ import annotations

import json
import re
import subprocess
import sys


class GpuMonitor:
    """Use NVML when it covers every adapter; retain Windows counters for mixed GPUs."""

    def __init__(self):
        self._windows_backend = sys.platform == "win32"
        self._available = False
        self._count = 0
        self._pynvml = None
        self._nvml_covers_all_adapters: bool | None = None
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
        return self._available or self._windows_backend

    def snapshot(self) -> list[dict]:
        if self._windows_backend:
            if self._nvml_covers_all_adapters:
                return self._nvml_snapshot()
            snaps = self._windows_snapshot()
            if snaps:
                if self._nvml_covers_all_adapters:
                    return self._nvml_snapshot()
                self._add_nvidia_data(snaps)
                return [
                    {key: value for key, value in snapshot.items() if not key.startswith("_")}
                    for snapshot in snaps
                ]
        return self._nvml_snapshot()

    def _nvml_snapshot(self) -> list[dict]:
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

    def _windows_snapshot(self) -> list[dict]:
        script = (
            "$engines = @(Get-CimInstance "
            "-ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine "
            "-ErrorAction Stop | Select-Object Name,UtilizationPercentage); "
            "$memory = @(Get-CimInstance "
            "-ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory "
            "-ErrorAction Stop | Select-Object Name,DedicatedUsage,SharedUsage); "
            "$controllers = @(Get-CimInstance Win32_VideoController | "
            "Where-Object { $_.PNPDeviceID -like 'PCI\\*' } | "
            "Select-Object Name,PNPDeviceID); "
            "[PSCustomObject]@{engines=$engines;memory=$memory;controllers=$controllers} | "
            "ConvertTo-Json -Compress -Depth 4"
        )
        try:
            result = subprocess.run(
                ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", script],
                capture_output=True,
                check=True,
                text=True,
                timeout=5,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            payload = json.loads(result.stdout)
        except (OSError, subprocess.SubprocessError, json.JSONDecodeError):
            return []
        if not isinstance(payload, dict):
            return []
        snapshots = self._parse_windows_counters(payload)
        controllers = payload.get("controllers")
        if isinstance(controllers, dict):
            controllers = [controllers]
        physical_controllers = [
            row for row in controllers or []
            if isinstance(row, dict)
            and str(row.get("PNPDeviceID", "")).upper().startswith("PCI\\")
            and row.get("Name")
        ]
        if self._pynvml is not None:
            self._nvml_covers_all_adapters = len(physical_controllers) == self._count
        if len(snapshots) == len(physical_controllers) == 1:
            snapshots[0]["name"] = physical_controllers[0]["Name"]
        return snapshots

    @staticmethod
    def _parse_windows_counters(payload: dict) -> list[dict]:
        devices: dict[tuple[int, int], dict] = {}

        def rows(value):
            if isinstance(value, dict):
                return [value]
            return value if isinstance(value, list) else []

        def device_for(name: str) -> dict | None:
            match = re.search(
                r"luid_(0x[0-9a-f]+)_(0x[0-9a-f]+)", name, re.IGNORECASE
            )
            if match is None:
                return None
            key = (int(match.group(1), 16), int(match.group(2), 16))
            return devices.setdefault(
                key,
                {
                    "name": "",
                    "vram_used_mb": 0,
                    "vram_total_mb": 0,
                    "gpu_percent": 0.0,
                    "temperature_c": None,
                    "_dedicated_used_bytes": 0,
                    "_shared_used_bytes": 0,
                },
            )

        for row in rows(payload.get("engines")):
            if not isinstance(row, dict):
                continue
            device = device_for(str(row.get("Name", "")))
            if device is not None:
                try:
                    device["gpu_percent"] += max(
                        0.0, float(row.get("UtilizationPercentage", 0))
                    )
                except (TypeError, ValueError):
                    continue

        for row in rows(payload.get("memory")):
            if not isinstance(row, dict):
                continue
            device = device_for(str(row.get("Name", "")))
            if device is None:
                continue
            dedicated = int(row.get("DedicatedUsage") or 0)
            shared = int(row.get("SharedUsage") or 0)
            device["_dedicated_used_bytes"] += dedicated
            device["_shared_used_bytes"] += shared
            device["vram_used_mb"] += (dedicated + shared) // (1024**2)

        snapshots = []
        for key in sorted(devices):
            device = devices[key]
            if (
                device["gpu_percent"] < 0.5
                and device["_dedicated_used_bytes"] == 0
                and device["_shared_used_bytes"] < 1024**2
            ):
                continue
            device["name"] = f"GPU Adapter {len(snapshots)}"
            device["gpu_percent"] = min(100, int(device["gpu_percent"]))
            snapshots.append(device)
        return snapshots

    def _add_nvidia_data(self, snapshots: list[dict]) -> None:
        nvml_devices = self._nvml_snapshot()
        unmatched = set(range(len(snapshots)))
        for nvml_device in nvml_devices:
            candidates = [
                index for index in unmatched
                if snapshots[index]["_dedicated_used_bytes"] > 0
            ]
            if not candidates:
                continue
            index = min(
                candidates,
                key=lambda i: abs(
                    snapshots[i]["_dedicated_used_bytes"]
                    - nvml_device["vram_used_mb"] * (1024**2)
                ),
            )
            snapshots[index].update({
                "name": nvml_device["name"],
                "vram_used_mb": nvml_device["vram_used_mb"],
                "vram_total_mb": nvml_device["vram_total_mb"],
                "gpu_percent": nvml_device["gpu_percent"],
                "temperature_c": nvml_device["temperature_c"],
            })
            unmatched.remove(index)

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
