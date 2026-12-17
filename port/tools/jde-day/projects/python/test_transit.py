import unittest

from transit import fare


class FareTest(unittest.TestCase):
    def test_distance_and_cap(self):
        for stops, expected in [(-1, 0), (0, 0), (1, 130), (4, 220), (10, 400), (11, 400)]:
            with self.subTest(stops=stops):
                self.assertEqual(fare(stops), expected)
