import unittest
from unittest.mock import patch

from PySide6.QtGui import QImage
from PySide6.QtWidgets import QApplication

from pyrodock.ui.chart import HistoryChart, interpolate_delayed_value
from pyrodock.ui.theme import Colors

_APP = QApplication.instance() or QApplication([])


class HistoryChartTests(unittest.TestCase):
    def test_chart_spans_width_and_draws_both_bounds_with_extra_sample(self):
        chart = HistoryChart(
            [("GPU", Colors.ACCENT)],
            "0–100%",
            history_len=3,
            sample_interval=1.0,
        )
        chart.resize(600, 68)
        chart.set_samples(
            [[(7.0, 50.0), (8.0, 50.0), (9.0, 50.0), (10.0, 50.0)]]
        )
        image = QImage(chart.size(), QImage.Format.Format_ARGB32)
        image.fill(0)
        with patch("pyrodock.ui.chart.time.monotonic", return_value=10.0):
            chart.render(image)

        plot_left = 2
        plot_top = 14
        plot_bottom = chart.height() - 2
        mid_y = round((plot_top + plot_bottom) / 2)
        left_pixel = image.pixelColor(plot_left + 4, mid_y)

        self.assertGreater(left_pixel.blue(), left_pixel.red())
        self.assertGreater(image.pixelColor(chart.width() // 2, plot_top).alpha(), 0)
        self.assertGreater(
            image.pixelColor(chart.width() // 2, plot_bottom).alpha(), 0
        )

    def test_delayed_value_eases_toward_the_following_sample(self):
        samples = ((0.0, 0.0), (1.0, 100.0))

        self.assertEqual(interpolate_delayed_value(samples, 0.0), 0.0)
        self.assertAlmostEqual(interpolate_delayed_value(samples, 0.5), 87.5)

    def test_chart_tracks_real_sample_period_and_ignores_manual_refresh_gap(self):
        chart = HistoryChart(
            [("GPU", Colors.ACCENT)],
            "0–100%",
            history_len=3,
            sample_interval=0.5,
        )

        chart.set_samples(
            [[(0.0, 0.0), (1.2, 20.0), (1.3, 40.0), (2.5, 60.0)]]
        )

        self.assertAlmostEqual(chart._display_interval, 1.2)


if __name__ == "__main__":
    unittest.main()
