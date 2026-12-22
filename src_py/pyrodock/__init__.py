"""PyroDock - floating control dock with plugins."""
__version__ = "0.1.0"

from pathlib import Path

from .app import App


def _default_config_path() -> Path:
    return Path("config.py.json")


def run(config_path: Path | None = None) -> int:
    if config_path is None:
        config_path = _default_config_path()
    app = App(config_path)
    return app.exec()
