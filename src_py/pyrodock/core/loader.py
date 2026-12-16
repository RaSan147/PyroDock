from __future__ import annotations

import importlib
import logging
from pathlib import Path

from .plugin import Plugin

log = logging.getLogger(__name__)


def load_plugins() -> list[type[Plugin]]:
    plugins_dir = Path(__file__).resolve().parent.parent / "plugins"
    package_name = __package__.rsplit(".", 1)[0]
    found: list[type[Plugin]] = []

    for child in sorted(plugins_dir.iterdir()):
        if not child.is_dir() or child.name.startswith("_"):
            continue
        module_name = f"{package_name}.plugins.{child.name}"
        try:
            mod = importlib.import_module(module_name)
        except Exception:
            log.exception("failed to import plugin %s", module_name)
            continue

        cls = getattr(mod, "PLUGIN", None)
        if cls is None or not (isinstance(cls, type) and issubclass(cls, Plugin)):
            log.warning("%s has no PLUGIN symbol; skipping", module_name)
            continue
        found.append(cls)

    found.sort(key=lambda c: (c.priority, c.id))
    return found
