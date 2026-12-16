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

    def test_delayed_value_eases_toward_the_known_next_sample(self):
        samples = ((0.0, 0.0), (1.0, 100.0))

        self.assertAlmostEqual(interpolate_delayed_value(samples, 0.0), 0.0)
        self.assertAlmostEqual(interpolate_delayed_value(samples, 0.25), 15.625)
        self.assertAlmostEqual(interpolate_delayed_value(samples, 0.5), 50.0)
        self.assertAlmostEqual(interpolate_delayed_value(samples, 0.75), 84.375)

    def test_chart_draws_the_delayed_newest_endpoint(self):
        chart = HistoryChart(
            [("GPU", Colors.ACCENT)],
            "0–100%",
            history_len=3,
            sample_interval=0.5,
        )
        chart.resize(200, 68)
        chart.set_samples([[(9.0, 0.0), (10.0, 100.0)]])
        image = QImage(chart.size(), QImage.Format.Format_ARGB32)
        image.fill(0)
        with patch("pyrodock.ui.chart.time.monotonic", return_value=10.0):
            chart.render(image)

        endpoint_colors = [
            image.pixelColor(x, y)
            for x in range(chart.width() - 8, chart.width() - 2)
            for y in range(37, 44)
        ]
        self.assertGreater(max(color.blue() for color in endpoint_colors), 100)


if __name__ == "__main__":
    unittest.main()
