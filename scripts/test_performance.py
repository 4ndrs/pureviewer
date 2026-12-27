import unittest

from performance import compare, report


class Report(unittest.TestCase):
    def test_only_a_consistent_slowdown_outside_observed_noise_is_flagged(self):
        before = {"frame": [10, 11, 12]}
        for times, warning in [([11, 12, 13], False), ([31, 32, 33], True)]:
            row, = compare(before, {"frame": times})
            self.assertEqual(row["slower"], warning)
            self.assertEqual(row["base_median"], 11)
            self.assertEqual(row["change"], times[1] - 11)

    def test_incompatible_fixtures_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "settings"):
            report({"settings": {"files": 100}}, {"settings": {"files": 200}})
