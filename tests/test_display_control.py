import unittest
from fractions import Fraction
from types import SimpleNamespace
from unittest.mock import call, patch

from PySide6.QtCore import QEvent, QObject

from powerdock.plugins.display.plugin import (
    ALT_VKS,
    CTRL_VKS,
    HOTKEY_VKS,
    DisplayPlugin,
    DisplayRequest,
)
from powerdock.plugins.display.control import (
    _parse_edid_monitor_name,
    monitor_names,
    scale_monitors,
    scale_pair,
    set_monitor_value,
)


class FakeMonitor:
    def __init__(
        self,
        brightness,
        contrast,
        description="Generic PnP Monitor",
        model="Test display",
    ):
        self.brightness = brightness
        self.contrast = contrast
        self.vcp = SimpleNamespace(description=description)
        self.model = model

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def get_luminance(self):
        return self.brightness

    def set_luminance(self, value):
        self.brightness = value

    def get_contrast(self):
        return self.contrast

    def set_contrast(self, value):
        self.contrast = value

    def get_vcp_capabilities(self):
        return {"model": self.model}


class FakeVCPError(Exception):
    pass


class FailedBrightnessMonitor(FakeMonitor):
    def get_luminance(self):
        raise FakeVCPError("DDC/CI checksum mismatch")


class DisplayControlTests(unittest.TestCase):
    def test_linked_hotkeys_use_windows_virtual_key_codes(self):
        self.assertEqual(
            HOTKEY_VKS,
            {120: -1, 121: 1},
        )
        self.assertEqual(CTRL_VKS, {17, 162, 163})
        self.assertEqual(ALT_VKS, {18, 164, 165})

    def test_hotkey_press_cooldown_limits_repeats_and_release_clears_keys(self):
        plugin = DisplayPlugin.__new__(DisplayPlugin)
        plugin._pressed_vks = set()
        plugin._last_hotkey_at = 0.0

        with (
            patch(
                "powerdock.plugins.display.plugin.time.monotonic",
                side_effect=(1.0, 1.06, 1.09),
            ),
            patch.object(DisplayPlugin, "_queue_action") as queue_action,
        ):
            plugin._on_press(SimpleNamespace(vk=162))
            plugin._on_press(SimpleNamespace(vk=164))
            f10 = SimpleNamespace(vk=121)
            plugin._on_press(f10)
            plugin._on_press(f10)
            plugin._on_press(SimpleNamespace(vk=120))

            self.assertEqual(
                queue_action.call_args_list,
                [
                    call(DisplayRequest("scale", value=1)),
                    call(DisplayRequest("scale", value=-1)),
                ],
            )

        plugin._on_release(SimpleNamespace(vk=162))
        plugin._on_release(SimpleNamespace(vk=164))
        plugin._on_release(SimpleNamespace(vk=120))
        self.assertEqual(plugin._pressed_vks, {121})
        plugin._on_release(f10)
        self.assertFalse(plugin._pressed_vks)

    def test_extract_vk_supports_key_code_values(self):
        self.assertEqual(
            DisplayPlugin._extract_vk(SimpleNamespace(value=SimpleNamespace(vk=120))),
            120,
        )
        self.assertIsNone(DisplayPlugin._extract_vk(object()))

    def test_window_deactivation_clears_pressed_virtual_keys(self):
        plugin = DisplayPlugin.__new__(DisplayPlugin)
        QObject.__init__(plugin)
        window = QObject()
        plugin.ctx = SimpleNamespace(window=window)
        plugin._pressed_vks = {162, 164}

        consumed = DisplayPlugin.eventFilter(
            plugin, window, QEvent(QEvent.Type.WindowDeactivate)
        )

        self.assertFalse(consumed)
        self.assertFalse(plugin._pressed_vks)

    def test_manual_slider_sets_one_selected_control_and_clamps(self):
        monitors = [FakeMonitor(2, 98), FakeMonitor(40, 50)]

        value = set_monitor_value(monitors, 1, "brightness", 110)

        self.assertEqual(value, 100)
        self.assertEqual([monitor.brightness for monitor in monitors], [2, 100])
        self.assertEqual([monitor.contrast for monitor in monitors], [98, 50])

    def test_linked_scale_is_proportional_and_changes_both_values(self):
        monitors = [FakeMonitor(40, 20), FakeMonitor(50, 25)]

        result = scale_monitors(monitors, [1], 1)

        self.assertEqual(result.updated, {1: (55, 28)})
        self.assertEqual(result.errors, {})
        self.assertEqual((monitors[0].brightness, monitors[0].contrast), (40, 20))
        self.assertEqual((monitors[1].brightness, monitors[1].contrast), (55, 28))

    def test_linked_scale_skips_a_monitor_with_a_vcp_read_error(self):
        monitors = [
            FailedBrightnessMonitor(40, 20),
            FakeMonitor(50, 25),
        ]

        result = scale_monitors(
            monitors, [0, 1], 1, recoverable_errors=(FakeVCPError,)
        )

        self.assertEqual(result.updated, {1: (55, 28)})
        self.assertEqual(result.errors, {0: "DDC/CI checksum mismatch"})
        self.assertEqual(
            (monitors[1].brightness, monitors[1].contrast), (55, 28)
        )

    def test_linked_scale_uses_fixed_brightness_points_and_preserves_ratio(self):
        self.assertEqual(scale_pair(5, 2, 1), (10, 4))
        self.assertEqual(scale_pair(10, 4, -1), (5, 2))
        self.assertEqual(scale_pair(40, 20, 1), (45, 23))
        self.assertEqual(scale_pair(0, 0, 1), (5, 0))
        self.assertEqual(scale_pair(100, 50, 1), (100, 50))
        self.assertEqual(scale_pair(1, 1, -1), (0, 0))

    def test_linked_scale_keeps_the_initial_ratio_over_repeated_steps(self):
        monitors = [FakeMonitor(40, 20)]
        ratios: dict[int, Fraction] = {}

        for _ in range(12):
            result = scale_monitors(monitors, [0], 1, ratios)

        self.assertEqual(result.updated, {0: (100, 50)})
        self.assertEqual((monitors[0].brightness, monitors[0].contrast), (100, 50))

    def test_monitor_names_include_indices_for_duplicate_models(self):
        monitors = [
            FakeMonitor(50, 50, model="Same model"),
            FakeMonitor(50, 50, model="Same model"),
        ]

        with patch(
            "powerdock.plugins.display.control._windows_edid_model_names",
            return_value=[None, None],
        ):
            self.assertEqual(
                monitor_names(monitors),
                ["Same model · 1", "Same model · 2"],
            )

    def test_monitor_names_prefer_ddc_model_and_fall_back_to_windows_description(self):
        monitors = [
            FakeMonitor(50, 50, model="GIGABYTE M27Q"),
            FakeMonitor(50, 50, description="Generic PnP Monitor", model=""),
        ]

        with patch(
            "powerdock.plugins.display.control._windows_edid_model_names",
            return_value=[None, None],
        ):
            self.assertEqual(
                monitor_names(monitors),
                ["GIGABYTE M27Q · 1", "Generic PnP Monitor · 2"],
            )

    def test_monitor_names_prefer_name_with_known_brand(self):
        monitors = [
            FakeMonitor(
                50,
                50,
                description="AOC 24G2",
                model="24G2",
            )
        ]

        with patch(
            "powerdock.plugins.display.control._windows_edid_model_names",
            return_value=[None],
        ):
            self.assertEqual(monitor_names(monitors), ["AOC 24G2 · 1"])

    def test_monitor_names_include_edid_model_after_detected_brand(self):
        monitors = [
            FakeMonitor(
                50,
                50,
                description="GIGABYTE",
                model="GIGABYTE",
            )
        ]

        with patch(
            "powerdock.plugins.display.control._windows_edid_model_names",
            return_value=["M27Q2"],
        ):
            self.assertEqual(monitor_names(monitors), ["GIGABYTE M27Q2 · 1"])

    def test_edid_parser_reads_monitor_name_descriptor(self):
        edid = bytearray(128)
        name_descriptor = b"\x00\x00\x00\xfc\x00M27Q2\n"
        edid[54:72] = name_descriptor.ljust(18, b"\x00")

        self.assertEqual(_parse_edid_monitor_name(bytes(edid)), "M27Q2")


if __name__ == "__main__":
    unittest.main()
