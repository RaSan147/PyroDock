from __future__ import annotations

import json
from pathlib import Path


class Config:
    """JSON-backed config with dotted-key access and manual save."""

    def __init__(self, path: Path):
        self._path = path
        self._data = self._load()
        self._dirty = False

    def _load(self) -> dict:
        if not self._path.exists():
            return {}
        try:
            return json.loads(self._path.read_text("utf-8"))
        except Exception:
            return {}

    def save(self) -> None:
        if not self._dirty:
            return
        self._path.parent.mkdir(parents=True, exist_ok=True)
        self._path.write_text(json.dumps(self._data, indent=2), "utf-8")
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
        if node.get(keys[-1]) != value:
            node[keys[-1]] = value
            self._dirty = True

    def scoped(self, scope: str) -> "ScopedConfig":
        return ScopedConfig(self, scope)

    @property
    def path(self) -> Path:
        return self._path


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
