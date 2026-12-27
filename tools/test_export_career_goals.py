import unittest

from export_career_goals import goals


def row(sort_id, turn, race=0, kind=1, determine=0, flag=0, value=(0, 0, 0), race_type=0):
    return {"sort_id": sort_id, "turn": turn, "race_id": race, "condition_type": kind, "race_type": race_type,
            "determine_race": determine, "determine_race_flag": flag,
            "condition_id": value[0], "condition_value_1": value[1], "condition_value_2": value[2]}


CALENDAR = {1007: [33], 1010: [34], 1015: [44], 1016: [44, 68], 1019: [70]}


class CareerGoalTests(unittest.TestCase):
    def test_only_a_date_that_every_branch_shares_is_certain(self):
        found = goals([
            row(1, 12, 9), row(2, 33, 1007, determine=3, flag=1), row(2, 34, 1010, determine=3, flag=2),
            row(3, 44, 1015, determine=3, flag=3), row(3, 44, 1016, determine=3, flag=4),
            row(4, 68, 1016, determine=3, flag=3), row(4, 68, 1016, determine=3, flag=4),
            row(5, 70, 1019, determine=4, flag=5), row(6, 74, 1, race_type=1),
        ], CALENDAR)
        self.assertEqual((found["race_turns"], found["race_ids"]), ([12, 44, 68], [0, 0, 1016]))
        self.assertEqual(found["branch_races"], [[[33, 1007], [34, 1010]], [[70, 1019]]])

    def test_the_default_branch_comes_first(self):
        found = goals([row(1, 33, 1007, determine=2, flag=1), row(1, 34, 1010, determine=1)], CALENDAR)
        self.assertEqual(found["branch_races"], [[[34, 1010], [33, 1007]]])

    def test_places_count_from_the_turn_after_the_goal_before(self):
        found = goals([
            row(1, 12, 9), row(2, 29, kind=3, value=(0, 5000, 0)), row(3, 49, kind=2, value=(300, 3, 4)),
        ], CALENDAR)
        self.assertEqual(found["fan_goals"], [[29, 5000]])
        self.assertEqual(found["place_goals"], [{"from": 30, "turn": 49, "grade": "GⅢ", "rank": 3, "count": 4}])


if __name__ == "__main__":
    unittest.main()
