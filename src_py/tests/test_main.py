import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from pyrodock import run
import main as entrypoint


def _write_config(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data), encoding="utf-8")


class RunConfigPathTests(unittest.TestCase):
    def test_cwd_config_with_app_wins(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            old_cwd = os.getcwd()
            os.chdir(temp_dir)
            appdata = Path(temp_dir) / "appdata"
            try:
                _write_config(
                    Path(temp_dir) / "config.py.json",
                    {"app": {"theme": "dark"}},
                )
                _write_config(
                    appdata / "PyroDock" / "config.py.json",
                    {"app": {"theme": "light"}},
                )
                with patch.dict(os.environ, {"APPDATA": str(appdata)}):
                    with patch("pyrodock.App") as app_class:
                        app_class.return_value.exec.return_value = 0

                        self.assertEqual(run(), 0)

                app_class.assert_called_once_with(Path("config.py.json"))
            finally:
                os.chdir(old_cwd)

    def test_legacy_cwd_config_yields_to_appdata(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            old_cwd = os.getcwd()
            os.chdir(temp_dir)
            appdata = Path(temp_dir) / "appdata"
            try:
                _write_config(Path(temp_dir) / "config.py.json", {"window": {}})
                _write_config(
                    appdata / "PyroDock" / "config.py.json",
                    {"app": {"theme": "dark"}},
                )
                with patch.dict(os.environ, {"APPDATA": str(appdata)}):
                    with patch("pyrodock.App") as app_class:
                        app_class.return_value.exec.return_value = 0

                        self.assertEqual(run(), 0)

                app_class.assert_called_once_with(
                    appdata / "PyroDock" / "config.py.json"
                )
            finally:
                os.chdir(old_cwd)

    def test_no_cwd_config_uses_appdata(self):
        with tempfile.TemporaryDirectory() as temp_dir:
            old_cwd = os.getcwd()
            os.chdir(temp_dir)
            appdata = Path(temp_dir) / "appdata"
            try:
                _write_config(
                    appdata / "PyroDock" / "config.py.json",
                    {"app": {"theme": "dark"}},
                )
                with patch.dict(os.environ, {"APPDATA": str(appdata)}):
                    with patch("pyrodock.App") as app_class:
                        app_class.return_value.exec.return_value = 0

                        self.assertEqual(run(), 0)

                app_class.assert_called_once_with(
                    appdata / "PyroDock" / "config.py.json"
                )
            finally:
                os.chdir(old_cwd)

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
