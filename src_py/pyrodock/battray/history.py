from __future__ import annotations

from dataclasses import dataclass, field
from itertools import pairwise
from pathlib import Path
from typing import Any, ClassVar

from .model import BatteryEta, ChargeStatus, DeviceKind


@dataclass
class HistoryEntry:
    last_charged: int = 0
    drain_rate: float | None = None
    charge_rate: float | None = None
    samples: list[tuple[int, int]] = field(default_factory=list)
    charge_events: list[int] = field(default_factory=list)
    initial_rate: float | None = None
    baseline_count: int = 0
    rate_blocked_through: int | None = None
    charging_session: bool = False

    def copy(self) -> HistoryEntry:
        return HistoryEntry(
            last_charged=self.last_charged,
            drain_rate=self.drain_rate,
            charge_rate=self.charge_rate,
            samples=list(self.samples),
            charge_events=list(self.charge_events),
            initial_rate=self.initial_rate,
            baseline_count=self.baseline_count,
            rate_blocked_through=self.rate_blocked_through,
            charging_session=self.charging_session,
        )


class BatteryHistory:
    BASELINE_DRAIN: ClassVar[dict[DeviceKind, float]] = {
        DeviceKind.Mouse: 1.45,
        DeviceKind.Headset: 2.5,
        DeviceKind.Keyboard: 1.5,
        DeviceKind.Gamepad: 7.0,
        DeviceKind.Speaker: 6.5,
        DeviceKind.Phone: 8.0,
        DeviceKind.Bluetooth: 8.0,
        DeviceKind.Laptop: 12.0,
        DeviceKind.Ups: 25.0,
    }

    BASELINE_CHARGE: ClassVar[dict[DeviceKind, float]] = {
        DeviceKind.Mouse: 60.0,
        DeviceKind.Headset: 45.0,
        DeviceKind.Keyboard: 35.0,
        DeviceKind.Gamepad: 45.0,
        DeviceKind.Speaker: 50.0,
        DeviceKind.Phone: 50.0,
        DeviceKind.Bluetooth: 50.0,
        DeviceKind.Laptop: 55.0,
        DeviceKind.Ups: 40.0,
    }

    def __init__(self, save_path: Path | None = None) -> None:
        self.entries: dict[str, HistoryEntry] = {}
        self.dirty = False
        self.save_path = save_path

    @classmethod
    def ephemeral(cls) -> BatteryHistory:
        return cls()

    @classmethod
    def load(cls, path: Path) -> BatteryHistory:
        history = cls(save_path=path)
        if not path.exists():
            return history
        try:
            text = path.read_text("utf-8")
        except OSError:
            return history
        loaded = cls.parse_ini(text)
        history.entries = loaded.entries
        return history

    @classmethod
    def parse_ini(cls, text: str) -> BatteryHistory:
        history = cls()
        for line in text.splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, body = line.split("=", 1)
            parts = body.split("|")
            if len(parts) < 4:
                continue
            try:
                last_charged = int(parts[0])
                drain = float(parts[1]) if parts[1] else None
                samples: list[tuple[int, int]] = []
                for sample in parts[2].split(","):
                    if not sample:
                        continue
                    timestamp, percent = sample.split(":", 1)
                    samples.append((int(timestamp), int(percent)))
                charge = float(parts[3]) if len(parts) > 3 and parts[3] else None
                events = [int(x) for x in parts[4].split(",") if x] if len(parts) > 4 else []
                initial = float(parts[5]) if len(parts) > 5 and parts[5] else None
                baseline_count = int(parts[6]) if len(parts) > 6 and parts[6] else 0
                blocked = int(parts[7]) if len(parts) > 7 and parts[7] else None
                charging = bool(int(parts[8])) if len(parts) > 8 else False
            except (ValueError, IndexError):
                continue
            history.entries[key] = HistoryEntry(
                last_charged=last_charged,
                drain_rate=drain,
                charge_rate=charge,
                samples=samples,
                charge_events=events,
                initial_rate=initial,
                baseline_count=baseline_count,
                rate_blocked_through=blocked,
                charging_session=charging,
            )
        return history

    def to_ini(self) -> str:
        lines = ["# BatTray battery history"]
        for key in sorted(self.entries):
            entry = self.entries[key]
            samples = ",".join(f"{t}:{p}" for t, p in entry.samples)
            drain = f"{entry.drain_rate:.3f}" if entry.drain_rate is not None else ""
            charge = f"{entry.charge_rate:.3f}" if entry.charge_rate is not None else ""
            initial = f"{entry.initial_rate:.3f}" if entry.initial_rate is not None else ""
            blocked = str(entry.rate_blocked_through) if entry.rate_blocked_through is not None else ""
            lines.append(
                f"{key}={entry.last_charged}|{drain}|{samples}|{charge}|"
                f"{','.join(map(str, entry.charge_events))}|{initial}|"
                f"{entry.baseline_count}|{blocked}|{int(entry.charging_session)}"
            )
        return "\n".join(lines) + "\n"

    def save_if_needed(self, now: int | None = None, force: bool = False) -> None:
        if not self.dirty and not force:
            return
        if self.save_path is None:
            self.dirty = False
            return
        try:
            self.save_path.parent.mkdir(parents=True, exist_ok=True)
            self.save_path.write_text(self.to_ini(), "utf-8")
        except OSError:
            pass
        self.dirty = False

    def last_known_percent(self, key: str, now: int, max_age: int) -> int | None:
        entry = self.entries.get(key)
        if entry is None:
            return None
        for timestamp, percent in reversed(entry.samples):
            age = now - timestamp
            if 0 <= age <= max_age:
                return percent
        return None

    def migrate_key(self, old_key: str, new_key: str) -> None:
        if old_key != new_key and new_key not in self.entries and old_key in self.entries:
            self.entries[new_key] = self.entries.pop(old_key)
            self.dirty = True

    def merge_history(self, old_key: str, new_key: str) -> None:
        if old_key == new_key:
            return
        old = self.entries.pop(old_key, None)
        if old is None:
            return
        current = self.entries.pop(new_key, None)
        if current is None:
            self.entries[new_key] = old
        else:
            if _newest(old) > _newest(current):
                old, current = current, old
            current.samples = sorted({sample: None for sample in current.samples}.keys() | {sample: None for sample in old.samples})
            current.samples = sorted(current.samples, key=lambda item: item[0])
            current.charge_events = sorted(set(current.charge_events) | set(old.charge_events))
            current.rate_blocked_through = max(
                filter(None, (current.rate_blocked_through, old.rate_blocked_through)), default=None
            )
            self.entries[new_key] = current
        self.dirty = True

    def record_and_compute(
        self,
        key: str,
        kind: DeviceKind,
        name: str,
        now: int,
        percent: int | None,
        status: ChargeStatus,
    ) -> tuple[BatteryEta | None, int | None, list[int]]:
        entry = self.entries.setdefault(key, HistoryEntry())
        if entry.samples and entry.samples[-1][0] > now:
            visible = [value for timestamp, value in entry.samples if timestamp <= now]
            return None, None, visible[-12:]

        old_len = len(entry.samples)
        entry.samples = [(t, p) for t, p in entry.samples if now - t <= 7 * 86400]
        if old_len != len(entry.samples):
            self.dirty = True

        was_charging = entry.charging_session
        if status in {"Charging", "Full"}:
            battery_used = (
                percent is not None
                and bool(entry.samples)
                and percent + 4 < entry.samples[-1][1]
            )
            if not was_charging or battery_used:
                entry.charge_events.append(now)
                self.dirty = True
            entry.charging_session = True
            entry.last_charged = now
        elif status == "Discharging" and was_charging:
            entry.charging_session = False
            self.dirty = True

        eta: BatteryEta | None = None
        if status == "Full":
            if percent is not None:
                last = entry.samples[-1] if entry.samples else None
                if last is None or last[1] != percent or now - last[0] >= 900:
                    entry.samples.append((now, percent))
                    self.dirty = True
            entry.samples = [(t, p) for t, p in entry.samples if now - t <= 7 * 86400]
            return None, None, entry.samples[-12:][-12:]

        if status == "Charging":
            if percent is not None:
                last = entry.samples[-1] if entry.samples else None
                should_push = last is None or last[1] != percent or now - last[0] >= 180
                if should_push:
                    entry.samples.append((now, percent))
                    self.dirty = True
                entry.samples = [(t, p) for t, p in entry.samples if now - t <= 7 * 86400]
                if percent < 100:
                    rate = _charge_rate(entry.samples)
                    if rate is not None:
                        previous = entry.charge_rate or self.BASELINE_CHARGE[kind]
                        entry.charge_rate = round(
                            min(300.0, max(5.0, 0.20 * rate + 0.80 * previous)), 3
                        )
                        if entry.charge_rate != previous:
                            self.dirty = True
                    effective = entry.charge_rate or self.BASELINE_CHARGE[kind]
                    eta_minutes = round((100 - percent) / effective * 60)
                    if 2 <= eta_minutes <= 600:
                        eta = BatteryEta(eta_minutes, measured=entry.charge_rate is not None)
                return eta, None, entry.samples[-12:][-12:]
            return None, None, entry.samples[-12:][-12:]

        if status == "Discharging":
            if percent is not None:
                last = entry.samples[-1] if entry.samples else None
                if last is not None and percent > last[1] + 4 and not was_charging:
                    entry.last_charged = now
                    entry.charge_events.append(now)
                    self.dirty = True
                should_push = last is None or last[1] != percent or now - last[0] >= 900
                if should_push:
                    entry.samples.append((now, percent))
                    self.dirty = True
                entry.samples = [(t, p) for t, p in entry.samples if now - t <= 7 * 86400]
                start = 0
                for index in range(len(entry.samples) - 1, -1, -1):
                    if entry.samples[index][0] < entry.last_charged:
                        start = index + 1
                        break
                cycle = entry.samples[start:]
                if percent != (entry.samples[-2][1] if len(entry.samples) > 1 else percent):
                    rate = _drain_rate(cycle[-10:])
                    if rate is not None:
                        base = self.BASELINE_DRAIN[kind]
                        previous = entry.drain_rate or base
                        entry.drain_rate = round(
                            min(base * 3.0, max(base * 0.35, 0.15 * rate + 0.85 * previous)), 3
                        )
                        if entry.drain_rate != previous:
                            self.dirty = True
                effective = entry.drain_rate or self.BASELINE_DRAIN[kind]
                if percent > 0 and effective > 0:
                    eta_minutes = round(percent / effective * 60)
                    if 5 <= eta_minutes <= 30000:
                        eta = BatteryEta(eta_minutes, measured=entry.drain_rate is not None)
                since = (
                    now - entry.last_charged
                    if entry.last_charged and now - entry.last_charged >= 60
                    else None
                )
                return eta, (since // 60 if since is not None else None), entry.samples[-12:][-12:]
            return None, None, entry.samples[-12:][-12:]

        if percent is not None:
            last = entry.samples[-1] if entry.samples else None
            if last is None or last[1] != percent or now - last[0] >= 900:
                entry.samples.append((now, percent))
                self.dirty = True
        entry.rate_blocked_through = now
        return None, None, entry.samples[-12:][-12:]

    def stats_for(
        self, key: str, kind: DeviceKind, name: str, now: int
    ) -> dict[str, Any]:
        entry = self.entries.get(key)
        if entry is None:
            return {
                "samples_24h": [],
                "samples_7d": [],
                "weekly_charges": 0,
                "avg_charge_days": None,
                "daily_drain_pct": self.BASELINE_DRAIN[kind] * 24.0,
                "health_trend": "calibrating",
                "is_measured": False,
            }
        samples_24h = [
            sample for sample in entry.samples if sample[0] >= now - 86400
        ]
        samples_7d = [
            sample for sample in entry.samples if sample[0] >= now - 7 * 86400
        ]
        events = [event for event in entry.charge_events if event >= now - 7 * 86400]
        avg = _average_days(entry.charge_events, now)
        initial = entry.initial_rate
        current = entry.drain_rate
        if initial is None or current is None or entry.baseline_count < 3:
            trend = "calibrating"
        else:
            delta = round((current / initial - 1) * 100)
            trend = "healthy" if delta <= 12 else "moderate" if delta <= 29 else "high"
        return {
            "samples_24h": samples_24h[-24:],
            "samples_7d": samples_7d[-28:],
            "weekly_charges": len(events),
            "avg_charge_days": avg,
            "daily_drain_pct": (entry.drain_rate or self.BASELINE_DRAIN[kind]) * 24.0,
            "health_trend": trend,
            "is_measured": entry.drain_rate is not None,
        }


def _newest(entry: HistoryEntry) -> int:
    return max(
        [entry.last_charged]
        + [sample[0] for sample in entry.samples]
        + entry.charge_events
        + ([entry.rate_blocked_through] if entry.rate_blocked_through is not None else [])
    )


def _drain_rate(samples: list[tuple[int, int]]) -> float | None:
    if len(samples) < 2:
        return None
    start = len(samples) - 1
    while start > 0 and samples[start - 1][1] >= samples[start][1]:
        start -= 1
    tail = samples[start:]
    transitions = [
        (tail[index][0], tail[index][1])
        for index in range(1, len(tail))
        if tail[index][1] < tail[index - 1][1]
    ]
    if len(transitions) >= 2:
        first, last = transitions[0], transitions[-1]
        elapsed = last[0] - first[0]
        drop = first[1] - last[1]
    else:
        first, last = tail[0], tail[-1]
        elapsed = last[0] - first[0]
        drop = first[1] - last[1]
    if elapsed < 600 or drop < 1:
        return None
    rate = drop * 3600 / elapsed
    return rate if 0.05 <= rate <= 500 else None


def _charge_rate(samples: list[tuple[int, int]]) -> float | None:
    if len(samples) < 2:
        return None
    start = len(samples) - 1
    while start > 0 and samples[start - 1][1] <= samples[start][1]:
        start -= 1
    tail = samples[start:]
    transitions = [
        (tail[index][0], tail[index][1])
        for index in range(1, len(tail))
        if tail[index][1] > tail[index - 1][1]
    ]
    if len(transitions) >= 2:
        first, last = transitions[0], transitions[-1]
        elapsed = last[0] - first[0]
        rise = last[1] - first[1]
    else:
        first, last = tail[0], tail[-1]
        elapsed = last[0] - first[0]
        rise = last[1] - first[1]
    if elapsed < 180 or rise < 1:
        return None
    rate = rise * 3600 / elapsed
    return rate if 0.05 <= rate <= 1000 else None


def _average_days(events: list[int], now: int) -> float | None:
    recent = [event for event in events if event >= now - 30 * 86400]
    if len(recent) < 2:
        return None
    total = sum(high - low for low, high in pairwise(recent))
    gaps = len(recent) - 1
    if gaps == 0:
        return None
    average = total / gaps / 86400
    return average if 0.1 <= average <= 60 else None