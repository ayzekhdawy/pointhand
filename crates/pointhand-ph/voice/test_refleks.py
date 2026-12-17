# SPDX-License-Identifier: Apache-2.0
"""Tests for the reflex decision: python -m unittest test_refleks (no model needed)."""

import unittest

from refleks import COMMANDS, DOWN, STOP, decide, grammar, wake_word


def words(*pairs):
    return [{"word": w, "conf": c, "start": 0.0, "end": 0.5} for w, c in pairs]


class Decide(unittest.TestCase):
    def test_short_command_counts(self):
        self.assertEqual(decide(words(("dur", 0.95)), 1, 0.6), "dur")
        self.assertEqual(COMMANDS[decide(words(("kay", 0.9), ("dır", 0.9)), 1, 0.6)], DOWN)

    def test_unknown_word_means_not_a_command(self):
        self.assertIsNone(decide(words(("[unk]", 0.5), ("atla", 1.0)), 2, 0.6))

    def test_long_speech_is_left_to_the_ai(self):
        # "bugün hava çok güzel" was forced into "biraz yavaş" by the small grammar
        self.assertIsNone(decide(words(("biraz", 1.0), ("yavaş", 1.0)), 4, 0.6))

    def test_low_confidence_is_ignored(self):
        self.assertIsNone(decide(words(("dur", 0.45)), 1, 0.6))

    def test_only_whole_phrases(self):
        self.assertIsNone(decide(words(("dur", 1.0), ("atla", 1.0)), 2, 0.6))

    def test_grammar_has_every_command_and_unk(self):
        self.assertTrue(set(COMMANDS) | {"[unk]"} <= set(grammar()))
        self.assertEqual(COMMANDS["durdur"], STOP)


class Wake(unittest.TestCase):
    def test_pointhand_wakes(self):
        self.assertEqual(wake_word("bu imtihan", ["bu", "imtihan"]), "wake")

    def test_pointhand_kapat_sleeps(self):
        self.assertEqual(wake_word("bu imtihan kapat", ["faith", "ten", "kapat"]), "sleep")

    def test_other_speech_is_not_the_wake_word(self):
        self.assertIsNone(wake_word("kay dır", ["kaydı"]))
        self.assertIsNone(wake_word("", ["bugün", "imtihan", "var", "mı", "sence", "acaba"]))


if __name__ == "__main__":
    unittest.main()
