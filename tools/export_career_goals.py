"""Write the career goals into trainees.json and grade and winner's fans into races.json.

They come from a local CN `master.mdb`, which is only read: `single_mode_route_race` holds the
goals, `single_mode_program` the races and `single_mode_fan_count` the fans per finishing place.
Everything else in the files stays as it is.
"""

from __future__ import annotations

import argparse
import json
import sqlite3
from itertools import groupby
from pathlib import Path

from update_manifest import update_manifest

GRADES = {100: "GⅠ", 200: "GⅡ", 300: "GⅢ", 400: "OP", 700: "Pre-OP"}
RACE, PLACES, FANS = 1, 2, 3
FINALS = (1, 2, 3)  # The race types that every trainee has.


def goals(rows: list[dict], calendar: dict[int, list[int]]) -> dict:
    """The goals of one character. `calendar` holds the turns of every race that can be planned."""
    def race_on(turn: int, races: set[int]) -> int:
        """The one race of that day, or 0 when it differs by branch or stands in no calendar."""
        only = next(iter(races)) if len(races) == 1 else 0
        return only if turn in calendar.get(only, []) else 0

    found = {"race_turns": [], "race_ids": [], "branch_races": [], "place_goals": [], "fan_goals": []}
    last = 0
    for _, group in groupby(sorted(rows, key=lambda row: row["sort_id"]), key=lambda row: row["sort_id"]):
        group = list(group)
        races = [row for row in group if row["condition_type"] == RACE and row["race_type"] not in FINALS]
        # The branch without a flag is the one the story takes by default.
        races.sort(key=lambda row: (row["determine_race_flag"] != 0, row["turn"]))
        days = {row["turn"]: {r["race_id"] for r in races if r["turn"] == row["turn"]} for row in races}
        certain = len(days) == 1 and (len(races) > 1 or races[0]["determine_race"] == 0)
        if certain:
            (turn, held), = days.items()
            found["race_turns"].append(turn)
            found["race_ids"].append(race_on(turn, held))
        elif days:
            found["branch_races"].append([[turn, race_on(turn, held)] for turn, held in days.items()])
        for row in group:
            if row["condition_type"] == PLACES:
                found["place_goals"].append({
                    "from": last + 1, "turn": row["turn"], "grade": GRADES[row["condition_id"]],
                    "rank": row["condition_value_1"], "count": row["condition_value_2"],
                })
            elif row["condition_type"] == FANS:
                found["fan_goals"].append([row["turn"], row["condition_value_1"]])
        last = max(row["turn"] for row in group)
    return found


def write(path: Path, table: dict, entries: list[dict]) -> None:
    lines = [json.dumps(entry, ensure_ascii=False, separators=(",", ":")) for entry in entries]
    head = f'{{"version":{table["version"]},"client":"{table["client"]}","entries":[\n'
    path.write_text(head + ",\n".join(lines) + "\n]}\n", encoding="utf-8", newline="\n")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mdb", type=Path, required=True, help="master.mdb of the same client version")
    parser.add_argument("--data", type=Path, default=Path(__file__).resolve().parents[1] / "resources/game_data")
    args = parser.parse_args()
    db = sqlite3.connect(args.mdb.resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row

    path = args.data / "races.json"
    table = json.loads(path.read_text(encoding="utf-8"))
    held: dict[int, set] = {}
    for row in db.execute(
        "select i.race_id, r.grade, p.need_fan_count, f.fan_count from single_mode_program p"
        " join race_instance i on i.id = p.race_instance_id join race r on r.id = i.race_id"
        ' join single_mode_fan_count f on f.fan_set_id = p.fan_set_id and f."order" = 1'
    ):
        held.setdefault(row["race_id"], set()).add((row["grade"], row["need_fan_count"], row["fan_count"]))
    races = []
    for entry in table["entries"]:
        (grade, need, win), = held[entry["id"]]
        # A maiden race has no date of its own, so nobody can plan it.
        if grade not in GRADES:
            continue
        if need != entry["fans"]:
            raise ValueError(f"{entry['id']}: {entry['fans']} fans to enter, the client says {need}")
        races.append(entry | {"grade": GRADES[grade], "win_fans": win})
    write(path, table, races)

    calendar = {race["id"]: race["turns"] for race in races}
    path = args.data / "trainees.json"
    table = json.loads(path.read_text(encoding="utf-8"))
    rows: dict[int, list[dict]] = {}
    for row in db.execute(
        "select g.*, i.race_id from single_mode_route_race g"
        " left join single_mode_program p on g.condition_type = 1 and p.id = g.condition_id"
        " left join race_instance i on i.id = p.race_instance_id"
    ):
        rows.setdefault(row["race_set_id"], []).append(dict(row))
    routes = dict(db.execute("select chara_id, race_set_id from single_mode_route where scenario_id = 0"))
    db.close()
    entries = [entry | goals(rows[routes[entry["chara_id"]]], calendar) for entry in table["entries"]]
    write(path, table, entries)
    update_manifest(args.data)
    print(f"{len(entries)} trainees, {len(races)} races")


if __name__ == "__main__":
    main()
