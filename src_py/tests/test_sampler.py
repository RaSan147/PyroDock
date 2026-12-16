import threading
import time
import unittest

from PySide6.QtCore import QCoreApplication, QObject, Slot

from pyrodock.core.sampler import PeriodicSampler


class PeriodicSamplerTests(unittest.TestCase):
    def test_slow_sampling_waits_before_starting_the_next_sample(self):
        sample_starts = []

        def sample():
            sample_starts.append(time.monotonic())
            time.sleep(0.06)

        sampler = PeriodicSampler(sample, 0.02, "slow-test-sampler")
        sampler.start()
        try:
            time.sleep(0.3)
        finally:
            sampler.stop()

        intervals = [
            later - earlier
            for earlier, later in zip(sample_starts, sample_starts[1:])
        ]
        self.assertGreaterEqual(len(intervals), 2)
        self.assertTrue(all(interval >= 0.075 for interval in intervals))

    def test_sampling_is_worker_thread_and_results_are_delivered_to_main_thread(self):
        app = QCoreApplication.instance() or QCoreApplication([])
        main_thread = threading.get_ident()
        sampled = threading.Event()
        delivered = threading.Event()
        sample_threads = []

        def sample():
            sample_threads.append(threading.get_ident())
            sampled.set()
            return object()

        class Receiver(QObject):
            delivery_thread = None

            @Slot(object, float)
            def receive(self, result, sampled_at):
                self.delivery_thread = threading.get_ident()
                delivered.set()

        receiver = Receiver()
        sampler = PeriodicSampler(sample, 0.5, "test-sampler")
        sampler.sample_ready.connect(receiver.receive)
        sampler.start()
        try:
            self.assertTrue(sampled.wait(1.0))
            deadline = time.monotonic() + 1.0
            while not delivered.is_set() and time.monotonic() < deadline:
                app.processEvents()
                time.sleep(0.005)
        finally:
            sampler.stop()

        self.assertTrue(delivered.is_set())
        self.assertNotEqual(sample_threads[0], main_thread)
        self.assertEqual(receiver.delivery_thread, main_thread)


if __name__ == "__main__":
    unittest.main()
