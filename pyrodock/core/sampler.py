from __future__ import annotations

import logging
import math
import threading
import time
from collections.abc import Callable

from PySide6.QtCore import QObject, Signal

log = logging.getLogger(__name__)


class PeriodicSampler(QObject):
    sample_ready = Signal(object, float)

    def __init__(
        self,
        sample: Callable[[], object],
        interval: float,
        name: str,
        parent: QObject | None = None,
    ):
        super().__init__(parent)
        if not math.isfinite(interval) or interval <= 0:
            raise ValueError("Sampling interval must be a positive finite number")
        self._sample = sample
        self._interval = interval
        self._name = name
        self._stop_event = threading.Event()
        self._wake_event = threading.Event()
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        if self._thread is not None:
            raise RuntimeError("Sampler has already been started")
        self._thread = threading.Thread(
            target=self._run,
            daemon=True,
            name=self._name,
        )
        self._thread.start()

    def request(self) -> None:
        if not self._stop_event.is_set():
            self._wake_event.set()

    def stop(self, timeout: float = 1.0) -> None:
        self._stop_event.set()
        self._wake_event.set()
        if self._thread is None or threading.current_thread() is self._thread:
            return
        self._thread.join(timeout)
        if self._thread.is_alive():
            log.warning("%s sampler did not stop within %.1f seconds", self._name, timeout)

    def _run(self) -> None:
        next_due = time.monotonic()
        while not self._stop_event.is_set():
            self._wake_event.clear()
            try:
                result = self._sample()
            except Exception:
                log.exception("%s sampling failed", self._name)
            else:
                if self._stop_event.is_set():
                    return
                self.sample_ready.emit(result, time.monotonic())

            next_due += self._interval
            now = time.monotonic()
            if next_due <= now:
                missed_intervals = int((now - next_due) // self._interval) + 1
                next_due += missed_intervals * self._interval
            if self._wake_event.wait(max(0.0, next_due - now)):
                next_due = time.monotonic()
