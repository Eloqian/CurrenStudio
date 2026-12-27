"""Add the icon and the running style, distance and ground limits of each skill to skills.json.

They come from the table `skill_data` of a local CN `master.mdb`, which is only read.
Everything else in the file stays as it is.
"""

from __future__ import annotations

import argparse
import json
import re
import sqlite3
from pathlib import Path

from update_manifest import update_manifest

# A runaway is a front runner to the game: its conditions say running_style==1 as well.
STYLES = {1: "front", 2: "pace", 3: "late", 4: "end"}
DISTANCES = {1: "sprint", 2: "mile", 3: "medium", 4: "long"}
SURFACES = {1: "turf", 2: "dirt"}
COMPARE = {
    "==": lambda a, b: a == b, "!=": lambda a, b: a != b,
    ">=": lambda a, b: a >= b, "<=": lambda a, b: a <= b,
    ">": lambda a, b: a > b, "<": lambda a, b: a < b,
}


def allowed(condition: str, field: str, values: set[int]) -> set[int]:
    """The values one condition can hold with. `@` separates alternatives, `&` joins terms."""
    found: set[int] = set()
    for alternative in condition.split("@"):
        left = set(values)
        for term in alternative.split("&"):
            if not re.match(rf"{field}\W", term):
                continue
            match = re.fullmatch(rf"{field}(==|!=|>=|<=|>|<)(\d+)", term)
            if not match:
                raise ValueError(f"cannot read {term!r}")
            left = {v for v in left if COMPARE[match[1]](v, int(match[2]))}
        found |= left
    return found


def limits(effects: list[tuple[str, str]], field: str, names: dict[int, str]) -> list[str]:
    """What a skill is limited to, or nothing. Either effect is enough for it to work."""
    every = set(names)
    found: set[int] = set()
    for precondition, condition in effects:
        found |= allowed(precondition, field, every) & allowed(condition, field, every)
    if not found:
        raise ValueError(f"no {field} is left in {effects}")
    return [] if found == every else [names[v] for v in sorted(found)]


def types(row: tuple) -> dict:
    icon, *conditions = row
    pre1, cond1, pre2, cond2 = (text or "" for text in conditions)
    effects = [(pre1, cond1)] + ([(pre2, cond2)] if pre2 or cond2 else [])
    return {
        "icon": icon,
        "styles": limits(effects, "running_style", STYLES),
        "distances": limits(effects, "distance_type", DISTANCES),
        "surfaces": limits(effects, "ground_type", SURFACES),
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mdb", type=Path, required=True, help="master.mdb of the same client version")
    parser.add_argument("--data", type=Path, default=Path(__file__).resolve().parents[1] / "resources/game_data")
    args = parser.parse_args()
    path = args.data / "skills.json"
    table = json.loads(path.read_text(encoding="utf-8"))
    db = sqlite3.connect(args.mdb.resolve().as_uri() + "?mode=ro", uri=True)
    rows = {row[0]: row[1:] for row in db.execute(
        "select id, icon_id, precondition_1, condition_1, precondition_2, condition_2 from skill_data")}
    db.close()
    lines = [json.dumps(entry | types(rows[entry["id"]]), ensure_ascii=False, separators=(",", ":"))
             for entry in table["entries"]]
    head = f'{{"version":{table["version"]},"client":"{table["client"]}","entries":[\n'
    path.write_text(head + ",\n".join(lines) + "\n]}\n", encoding="utf-8", newline="\n")
    update_manifest(args.data)
    print(f"{len(lines)} skills -> {path.name}")


if __name__ == "__main__":
    main()
