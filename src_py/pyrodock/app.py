from __future__ import annotations

import sys
from pathlib import Path

from PySide6.QtWidgets import QApplication

from .config import Config
from .core.loader import load_plugins
from .ui.theme import load_plex
from .ui.window import DockWindow


class App:
    def __init__(self, config_path: Path):
        self._qapp = QApplication(sys.argv)
        load_plex()
        self._qapp.setApplicationName("pyrodock")
        self._qapp.setQuitOnLastWindowClosed(True)

        self._config = Config(config_path)
        self._window = DockWindow(self._config)

        for plugin_cls in load_plugins():
            self._window.register_plugin(plugin_cls)

        self._window.finish_setup()

    def exec(self) -> int:
        self._window.show()
        return self._qapp.exec()
