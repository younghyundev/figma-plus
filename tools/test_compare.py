import unittest

from compare import summarize


class CompareTests(unittest.TestCase):
    def test_physical_memory_and_mach_time(self):
        frames = [{"app": {(1, 80): (size << 20, ticks),
                            (2, 2): (4 << 20, 10)}}
                  for size, ticks in [(1, 0), (6, 12000000), (2, 24000000)]]
        result = summarize(frames, 2, 125 / 3)["app"]
        self.assertEqual(result, dict(processes=2, median_MiB=6, peak_MiB=10,
                                      delta_MiB=1, cpu_pct_one_core=50))

    def test_reused_pid_invalidates_the_run(self):
        frames = [{"app": {(1, start): (1, 2)}} for start in (3, 4)]
        with self.assertRaises(SystemExit):
            summarize(frames, 1, 1)
