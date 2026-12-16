import unittest

from powerdock.plugins.obs.controller import ObsController


class ObsControllerTests(unittest.TestCase):
    def test_updated_settings_invalidate_existing_connection(self):
        controller = ObsController("old-host", 4455, "old-password")
        controller._ws = object()

        controller.update_connection_settings("new-host", 4456, "new-password")

        self.assertEqual(controller.host, "new-host")
        self.assertEqual(controller.port, 4456)
        self.assertEqual(controller.password, "new-password")
        self.assertIsNone(controller._ws)


if __name__ == "__main__":
    unittest.main()
