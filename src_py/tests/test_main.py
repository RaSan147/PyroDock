import unittest
from pathlib import Path
from unittest.mock import patch

from pyrodock import run
import main as entrypoint


class RunConfigPathTests(unittest.TestCase):
    def test_default_config_path_uses_working_directory(self):
        with patch("pyrodock.App") as app_class:
            app_class.return_value.exec.return_value = 0

            self.assertEqual(run(), 0)

        app_class.assert_called_once_with(Path("config.py.json"))

    def test_explicit_config_path_overrides_default(self):
        config_path = Path("C:/Users/test/AppData/Roaming/PyroDock/custom.json")
        with patch("pyrodock.App") as app_class:
            app_class.return_value.exec.return_value = 0

            self.assertEqual(run(config_path), 0)

        app_class.assert_called_once_with(config_path)


class MainArgumentTests(unittest.TestCase):
    def test_removes_config_path_before_creating_qt_app(self):
        config_path = Path("C:/Users/test/AppData/Roaming/PyroDock/config.py.json")
        with patch.object(entrypoint.sys, "argv", ["main.py", str(config_path)]), patch.object(
            entrypoint, "run", return_value=0
        ) as run_mock:
            self.assertEqual(entrypoint.main(), 0)
            run_mock.assert_called_once_with(config_path)
            self.assertEqual(entrypoint.sys.argv, ["main.py"])


if __name__ == "__main__":
    unittest.main()
