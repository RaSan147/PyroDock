from __future__ import annotations

from collections import deque

from PySide6.QtCore import Slot
from PySide6.QtWidgets import QMenu

from ...core.plugin import Plugin, PluginContext, SettingField
from ...core.sampler import PeriodicSampler
from ...ui.chart import HISTORY_LENGTH, SAMPLE_INTERVAL_SECONDS, HistoryChart
from ...ui.theme import Colors
from ...ui.widgets import Tile
from .monitor import GpuMonitor

_FIGURE_SPACE = "\u2007"


def _selected_temperature(snapshots: list[dict], mode: str | int) -> int | None:
    if not snapshots:
        return None
    if mode == "merged":
        temperatures = [
            snapshot["temperature_c"]
            for snapshot in snapshots
            if snapshot.get("temperature_c") is not None
        ]
        return max(temperatures, default=None)
    index = mode if isinstance(mode, int) and mode < len(snapshots) else 0
    return snapshots[index].get("temperature_c")


def _normalized_mode(mode: object, snapshots: list[dict]) -> str | int:
    if mode == "merged":
        return "merged"
    if type(mode) is int and 0 <= mode < len(snapshots):
        return mode
    return "merged"


def _page_snapshot(
    snapshots: list[dict], merged: dict | None, mode: str | int
) -> dict | None:
    if mode == "merged":
        return merged
    if type(mode) is int and 0 <= mode < len(snapshots):
        return snapshots[mode]
    return merged


class GpuPlugin(Plugin):
    id = "gpu"
    name = "GPU"
    icon = "gpu"
    priority = 10

    def __init__(self, ctx: PluginContext):
        super().__init__(ctx)
        self._monitor: GpuMonitor | None = None
        self._last_snap: dict | None = None
        self._merged_snap: dict | None = None
        self._snapshots: list[dict] = []
        self._gpu_available = False
        self._mode = ctx.config.get("mode", default="merged")
        self._interval = float(
            ctx.config.get("sample_interval_seconds", default=SAMPLE_INTERVAL_SECONDS)
        )
        self._history: deque[tuple[float, float, float, float | None]] = deque(
            maxlen=HISTORY_LENGTH + 1
        )
        self._chart: HistoryChart | None = None
        self._sampler = PeriodicSampler(
            self._sample,
            self._interval,
            "gpu-monitor",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()

    def settings_fields(self) -> tuple[SettingField, ...]:
        return (
            SettingField(
                "sample_interval_seconds",
                "Sample interval",
                "float",
                "How often GPU metrics are sampled.",
                minimum=0.25,
                maximum=5.0,
                step=0.25,
                default=SAMPLE_INTERVAL_SECONDS,
            ),
        )

    def apply_settings(self, values: dict[str, object]) -> None:
        super().apply_settings(values)
        interval = float(values.get("sample_interval_seconds", self._interval))
        if interval != self._interval:
            self._set_interval(interval)

    def retheme(self) -> None:
        if self._chart is not None:
            self._chart.set_series_colors(
                [Colors.ACCENT, Colors.WARNING, Colors.DANGER]
            )

    def _set_interval(self, interval: float) -> None:
        self._interval = interval
        self._sampler.stop()
        self._sampler = PeriodicSampler(
            self._sample,
            interval,
            "gpu-monitor",
            self,
        )
        self._sampler.sample_ready.connect(self._apply_sample)
        self._sampler.start()
        if self._chart is not None:
            self._chart.set_sample_interval(interval)

    def create_tile(self) -> Tile:
        tile = Tile(self.icon)
        tile.title("GPU").subtitle("Loading...")
        tile.action("chevron-right", "Next GPU", self._cycle_mode)
        self._chart = HistoryChart(
            [
                ("GPU", Colors.ACCENT),
                ("VRAM", Colors.WARNING),
                ("Temp °C", Colors.DANGER),
            ],
            "0–100% / °C",
            history_len=HISTORY_LENGTH,
            sample_interval=self._interval,
        )
        tile.add_detail_widget(self._chart)
        self._tile = tile
        if self._history:
            self._chart.set_samples(
                [
                    [(sample[0], sample[1]) for sample in self._history],
                    [(sample[0], sample[2]) for sample in self._history],
                    [
                        (sample[0], sample[3])
                        for sample in self._history
                        if sample[3] is not None
                    ],
                ]
            )
        if self._snapshots:
            self._update_tile()
        self._refresh()
        return tile

    def header_text(self) -> tuple[str, str]:
        snap = self._last_snap
        if snap is None:
            return ("GPU -", "muted")
        pct = snap["gpu_percent"]
        vram_used = snap["vram_used_mb"] / 1024.0
        vram_total = snap["vram_total_mb"] / 1024.0
        pct_text = str(pct).rjust(3, _FIGURE_SPACE)
        if vram_total:
            memory_text = (
                f"{vram_used:.1f}".rjust(5, _FIGURE_SPACE)
                + "/"
                + f"{vram_total:.0f}".rjust(4, _FIGURE_SPACE)
                + "G"
            )
        else:
            memory_text = f"{vram_used:.1f}G used"
        color = "success" if pct < 40 else "warning" if pct < 75 else "danger"
        return (f"GPU {pct_text}% · {memory_text}", color)

    def header_gpu_temperature(self) -> str | None:
        temperature = (
            None if self._last_snap is None else self._last_snap["temperature_c"]
        )
        return None if temperature is None else f"GPU {temperature}°C"

    def primary_action(self) -> None:
        self._cycle_mode()

    def menu(self) -> QMenu | None:
        m = QMenu()
        m.addAction("Cycle display mode", self._cycle_mode)
        m.addAction("Refresh now", self._refresh)
        return m

    def dispose(self) -> None:
        self._sampler.stop()

    def _refresh(self) -> None:
        self._sampler.request()

    def _sample(self) -> tuple[bool, list[dict], dict | None]:
        if self._monitor is None:
            self._monitor = GpuMonitor()
        available = self._monitor.available
        snaps = self._monitor.snapshot() if available else []
        return available, snaps, self._monitor.merged(snaps)

    @Slot(object, float)
    def _apply_sample(self, sample: object, sampled_at: float) -> None:
        if not isinstance(sample, tuple) or len(sample) != 3:
            raise TypeError("GPU monitor returned an invalid sample")
        available, snaps, merged = sample
        self._gpu_available = bool(available)
        if not isinstance(snaps, list):
            raise TypeError("GPU monitor returned invalid device snapshots")
        self._mode = _normalized_mode(self._mode, snaps)
        if self.ctx.config.get("mode") != self._mode:
            self.ctx.config.set("mode", self._mode)
        if not snaps:
            self._last_snap = None
            self._merged_snap = None
            self._snapshots = []
            if self._tile is not None:
                message = (
                    "GPU counters unavailable"
                    if self._gpu_available
                    else "GPU monitoring unavailable"
                )
                self._tile.title("No GPU detected").subtitle(message)
                self._tile.set_status("muted")
            self.header_changed.emit()
            return

        if not isinstance(merged, dict):
            raise TypeError("GPU monitor returned an invalid sample")
        self._snapshots = snaps
        self._merged_snap = merged
        self._last_snap = _page_snapshot(snaps, merged, self._mode)
        gpu_percent, vram_percent = self._displayed_values(snaps)
        temperature = _selected_temperature(snaps, self._mode)
        self._history.append(
            (
                sampled_at,
                gpu_percent,
                vram_percent,
                None if temperature is None else float(temperature),
            )
        )
        if self._chart is not None:
            self._chart.set_samples(
                [
                    [(sample[0], sample[1]) for sample in self._history],
                    [(sample[0], sample[2]) for sample in self._history],
                    [
                        (sample[0], sample[3])
                        for sample in self._history
                        if sample[3] is not None
                    ],
                ]
            )
        self._update_tile()

    def _displayed_values(self, snaps: list[dict]) -> tuple[float, float]:
        if self._mode == "merged":
            used_mb = sum(s["vram_used_mb"] for s in snaps)
            total_mb = sum(s["vram_total_mb"] for s in snaps)
            gpu_percent = sum(s["gpu_percent"] for s in snaps) // len(snaps)
        else:
            idx = (
                self._mode
                if isinstance(self._mode, int) and self._mode < len(snaps)
                else 0
            )
            snap = snaps[idx]
            used_mb = snap["vram_used_mb"]
            total_mb = snap["vram_total_mb"]
            gpu_percent = snap["gpu_percent"]
        vram_percent = used_mb * 100 / total_mb if total_mb else 0.0
        return gpu_percent, vram_percent

    def _update_tile(self) -> None:
        if self._tile is None or not self._snapshots:
            return
        if self._mode == "merged":
            used_mb = sum(s["vram_used_mb"] for s in self._snapshots)
            total_mb = sum(s["vram_total_mb"] for s in self._snapshots)
            gpu_percent = (
                sum(s["gpu_percent"] for s in self._snapshots)
                // len(self._snapshots)
            )
            label = f"All GPUs ({len(self._snapshots)})"
        else:
            idx = (
                self._mode
                if isinstance(self._mode, int) and self._mode < len(self._snapshots)
                else 0
            )
            snap = self._snapshots[idx]
            used_mb = snap["vram_used_mb"]
            total_mb = snap["vram_total_mb"]
            gpu_percent = snap["gpu_percent"]
            label = snap["name"]

        self._tile.title(f"{label} · GPU {gpu_percent}%")
        memory_text = (
            f"GPU memory {used_mb / 1024:.1f}/{total_mb / 1024:.1f} GB"
            if total_mb
            else f"GPU memory {used_mb / 1024:.1f} GB used"
        )
        temperature = _selected_temperature(self._snapshots, self._mode)
        if temperature is not None:
            memory_text += f" · {temperature}°C"
        self._tile.subtitle(memory_text)
        status = (
            "success" if gpu_percent < 40
            else "warning" if gpu_percent < 75
            else "danger"
        )
        self._tile.set_status(status)
        self.header_changed.emit()

    def _cycle_mode(self) -> None:
        if not self._gpu_available or not self._snapshots:
            return
        modes: list = ["merged", *range(len(self._snapshots))]
        try:
            i = modes.index(self._mode)
        except ValueError:
            i = 0
        self._mode = modes[(i + 1) % len(modes)]
        self.ctx.config.set("mode", self._mode)
        self._last_snap = _page_snapshot(
            self._snapshots, self._merged_snap, self._mode
        )
        self._update_tile()
        self._sampler.request()
