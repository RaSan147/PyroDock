"""PyroDock - floating control dock with plugins."""
__version__ = "0.1.0"

from pathlib import Path

from .app import App


def run() -> int:
    app = App(Path.home() / ".config" / "pyrodock" / "config.json")
    return app.exec()
