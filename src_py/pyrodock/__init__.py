"""PyroDock - floating control dock with plugins."""
__version__ = "0.1.0"

import json
import os
from pathlib import Path

from .app import App


def _has_app_section(path: Path) -> bool:
    try:
        data = json.loads(path.read_text("utf-8"))
    except (OSError, ValueError):
        return False
    app = data.get("app") if isinstance(data, dict) else None
    return isinstance(app, dict) and bool(app)


def _default_config_path() -> Path:
    cwd_config = Path("config.py.json")
    appdata = os.environ.get("APPDATA")
    appdata_config = (
        Path(appdata) / "PyroDock" / "config.py.json" if appdata else None
    )
    if cwd_config.exists():
        if (
            appdata_config is not None
            and appdata_config.exists()
            and not _has_app_section(cwd_config)
        ):
            return appdata_config
        return cwd_config
    if appdata_config is not None and appdata_config.exists():
        return appdata_config
    return cwd_config


def run(config_path: Path | None = None) -> int:
    if config_path is None:
        config_path = _default_config_path()
    app = App(config_path)
    return app.exec()
