import unittest

from textstats import average_word_length, most_common_word, word_count


class TextStatsTest(unittest.TestCase):
    def test_word_count_ignores_extra_spaces(self):
        self.assertEqual(word_count("hello   world  "), 2)

    def test_average_word_length(self):
        self.assertEqual(average_word_length("ab abcd"), 3)

    def test_average_word_length_empty(self):
        self.assertEqual(average_word_length(""), 0)

    def test_most_common_word_ignores_punctuation(self):
        self.assertEqual(most_common_word("Cats, cats and dogs."), "cats")


if __name__ == "__main__":
    unittest.main()
