import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from PySide6.QtCore import QPoint
from PySide6.QtGui import QContextMenuEvent
from PySide6.QtWidgets import QApplication

from powerdock.config import Config
from powerdock.ui.window import DockWindow
from powerdock.ui.widgets import Header

_APP = QApplication.instance() or QApplication([])


class PillVisibilityTests(unittest.TestCase):
    def test_empty_pill_bar_emits_context_menu_request(self):
        header = Header()
        header.resize(320, 50)
        pill = header.add_pill()
        pill.update_state("VPN off", "warning")
        header.show()
        _APP.processEvents()
        self.assertGreater(header._pill_bar.width(), 0)
        self.assertLess(pill.width(), header._pill_bar.width())
        requests = []
        header.pill_bar_context_menu_requested.connect(requests.append)

        event = QContextMenuEvent(
            QContextMenuEvent.Reason.Mouse,
            QPoint(5, 5),
            QPoint(25, 25),
        )
        QApplication.sendEvent(header._pill_bar, event)

        self.assertEqual(len(requests), 1)
        header.close()

    def test_pills_are_disabled_by_default_and_can_be_toggled(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            config = Config(Path(temp_dir) / "config.json")
            pill = SimpleNamespace(text=lambda: "GPU", visible=None)
            pill.setVisible = lambda visible: setattr(pill, "visible", visible)
            window = SimpleNamespace(
                _config=config,
                _pills={"gpu": pill},
            )

            self.assertFalse(DockWindow._pill_enabled(window, "gpu"))

            DockWindow._set_pill_enabled(window, "gpu", True)
            self.assertTrue(DockWindow._pill_enabled(window, "gpu"))
            self.assertTrue(pill.visible)

            DockWindow._set_pill_enabled(window, "gpu", False)
            self.assertFalse(DockWindow._pill_enabled(window, "gpu"))
            self.assertFalse(pill.visible)


if __name__ == "__main__":
    unittest.main()
