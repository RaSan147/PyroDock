from __future__ import annotations

import json
import os
import tempfile
from dataclasses import dataclass, fields as dc_fields
from pathlib import Path
from typing import Any

from PySide6.QtCore import QObject, QTimer, Signal


@dataclass(frozen=True)
class AppConfig:
    """Typed global program-wide configuration with defaults and coercion.

    Mirrors the ``app`` section of the JSON config file. Every field has a
    default so a missing or corrupt config file degrades gracefully.
    """

    theme: str = "dark"
    accent: str = "blue"
    opacity: float = 0.86
    animations: bool = True
    always_on_top: bool = True
    pill_action: str = "plugin"
    start_expanded: bool = False
    backdrop: str = "mica"

    @classmethod
    def field_defaults(cls) -> dict[str, Any]:
        return {f.name: f.default for f in dc_fields(cls)}

    @classmethod
    def coerce_value(cls, key: str, value: Any) -> Any:
        """Coerce and validate a single config value against its default type."""
        defaults = cls.field_defaults()
        default = defaults.get(key)
        if default is None:
            return value
        if isinstance(default, bool):
            return bool(value)
        if isinstance(default, int) and not isinstance(default, bool):
            try:
                return int(value)
            except (TypeError, ValueError, OverflowError):
                return default
        if isinstance(default, float):
            try:
                return float(value)
            except (TypeError, ValueError, OverflowError):
                return default
        if isinstance(default, str):
            return str(value)
        if isinstance(default, list):
            return list(value) if isinstance(value, (list, tuple)) else default
        return value

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "AppConfig":
        """Build an AppConfig from a raw dict, coercing types and applying
        defaults for missing fields."""
        kwargs: dict[str, Any] = {}
        for f in dc_fields(cls):
            if f.name in data:
                kwargs[f.name] = cls.coerce_value(f.name, data[f.name])
            else:
                kwargs[f.name] = f.default
        return cls(**kwargs)

    def to_dict(self) -> dict[str, Any]:
        result: dict[str, Any] = {}
        for f in dc_fields(self.__class__):
            value = getattr(self, f.name)
            if value is not None:
                result[f.name] = value
        return result


class Config(QObject):
    """JSON-backed config with typed global settings, scoped plugin views,
    change notifications, and atomic saves.

    The dotted-key ``get``/``set`` API is preserved for backward
    compatibility with plugins and the shell. The ``app`` section is
    additionally exposed as a typed :class:`AppConfig` via :attr:`app_config`.
    """

    changed = Signal(str, object)

    _VALID_THEMES = ("system", "dark", "light")
    _VALID_ACCENTS = ("blue", "violet", "emerald", "amber", "rose")
    _VALID_BACKDROPS = ("hyperglass", "mica", "acrylic", "solid", "none")
    _VALID_PILL_ACTIONS = ("plugin", "all")

    def __init__(self, path: Path):
        super().__init__()
        self._path = path
        self._data: dict[str, Any] = self._load()
        self._dirty = False
        self._app = AppConfig.from_dict(self._data.get("app", {}))
        self._save_timer = QTimer(self)
        self._save_timer.setSingleShot(True)
        self._save_timer.setInterval(500)
        self._save_timer.timeout.connect(self._do_save)

    def _load(self) -> dict[str, Any]:
        if not self._path.exists():
            return {}
        try:
            return json.loads(self._path.read_text("utf-8"))
        except Exception:
            return {}

    @property
    def app_config(self) -> AppConfig:
        """Typed view of the global ``app`` configuration section."""
        return self._app

    @property
    def path(self) -> Path:
        return self._path

    def _persist_app(self) -> None:
        self._data["app"] = self._app.to_dict()

    def _write_atomic(self) -> None:
        """Write config atomically via temp file + fsync + rename.

        Mirrors the battray write_atomic pattern: never leave a partially
        written config on disk.
        """
        self._path.parent.mkdir(parents=True, exist_ok=True)
        text = json.dumps(self._data, indent=2) + "\n"
        fd, tmp = tempfile.mkstemp(
            dir=str(self._path.parent), prefix=".cfg-", suffix=".tmp"
        )
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                f.write(text)
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp, self._path)
        except Exception:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise

    def save(self) -> None:
        if not self._dirty:
            return
        self._persist_app()
        self._save_timer.start()

    def flush(self) -> None:
        """Write pending changes to disk immediately."""
        self._save_timer.stop()
        self._do_save()

    def _do_save(self) -> None:
        if not self._dirty:
            return
        self._write_atomic()
        self._dirty = False

    def get(self, *keys, default=None):
        node = self._data
        for key in keys:
            if not isinstance(node, dict) or key not in node:
                return default
            node = node[key]
        return node

    def set(self, value, *keys) -> None:
        node = self._data
        for key in keys[:-1]:
            if key not in node or not isinstance(node[key], dict):
                node[key] = {}
            node = node[key]
        last = keys[-1]
        if node.get(last) != value:
            node[last] = value
            self._dirty = True
            self.changed.emit(".".join(keys), value)
            if keys[0] == "app" and len(keys) == 2:
                self._apply_app_override(last, value)

    def _apply_app_override(self, key: str, value: Any) -> None:
        """Keep the typed AppConfig in sync when the raw dict is mutated."""
        try:
            coerced = AppConfig.coerce_value(key, value)
        except Exception:
            return
        object.__setattr__(self._app, key, coerced)

    def set_app(self, key: str, value: Any) -> None:
        """Typed setter for a global app-config field. Validates, coerces,
        persists, and emits ``changed``."""
        coerced = AppConfig.coerce_value(key, value)
        object.__setattr__(self._app, key, coerced)
        self._data.setdefault("app", {})[key] = coerced
        self._dirty = True
        self.changed.emit(f"app.{key}", coerced)

    def scoped(self, scope: str) -> "ScopedConfig":
        return ScopedConfig(self, scope)


class ScopedConfig:
    """Config view namespaced under one key - what plugins get."""

    def __init__(self, parent: Config, scope: str):
        self._parent = parent
        self._scope = scope

    def get(self, key: str, default=None):
        return self._parent.get(self._scope, key, default=default)

    def set(self, key: str, value) -> None:
        self._parent.set(value, self._scope, key)

    @property
    def path(self) -> Path:
        return self._parent.path
