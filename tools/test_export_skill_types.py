import unittest

from export_skill_types import types


class SkillTypeTests(unittest.TestCase):
    def limits(self, *conditions):
        row = types((20011, *conditions, *[""] * (4 - len(conditions))))
        return row["styles"], row["distances"]

    def test_alternatives_add_up_and_terms_narrow_down(self):
        self.assertEqual(self.limits("", "running_style==2&is_overtake==1@running_style==3"), (["pace", "late"], []))
        self.assertEqual(self.limits("", "distance_type==4&running_style==3"), (["late"], ["long"]))
        self.assertEqual(self.limits("", "running_style==2@order>=3"), ([], []), "one way without a limit")
        self.assertEqual(self.limits("running_style==4", "phase>=2"), (["end"], []))

    def test_the_ground_is_a_limit_of_its_own(self):
        surfaces = lambda *conditions: types((20011, *conditions, "", ""))["surfaces"]
        self.assertEqual(surfaces("", "ground_type==2&phase>=2"), ["dirt"])
        self.assertEqual(surfaces("", "ground_type==1@ground_type==2"), [])
        self.assertEqual(surfaces("", "distance_type==4"), [])

    def test_other_comparisons_and_a_second_effect_count(self):
        self.assertEqual(self.limits("", "distance_type!=1"), ([], ["mile", "medium", "long"]))
        self.assertEqual(self.limits("", "distance_type>=3"), ([], ["medium", "long"]))
        self.assertEqual(self.limits("", "distance_type==3", "", "distance_type!=3"), ([], []))

    def test_fields_about_rivals_are_no_limit_and_unknown_terms_stop(self):
        self.assertEqual(self.limits("", "running_style_count_same<=1"), ([], []))
        with self.assertRaises(ValueError):
            self.limits("", "running_style=2")


if __name__ == "__main__":
    unittest.main()
