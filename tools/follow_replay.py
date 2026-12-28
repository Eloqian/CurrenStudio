"""Play a recorded career through the follow path and compare the advice with the recording.

    python tools/follow_replay.py <run dir> <preflight.json> <out.jsonl> [from/to]
    python tools/follow_replay.py <run dir> --stills <preflight.json> <out.jsonl> [from/to]
    python tools/follow_replay.py <run dir> --report <out.jsonl>

The run directory holds config.json, video.jsonl, video/ and events.jsonl of an automatic
career. Recordings show a private account: keep them and everything made from them local.
ffmpeg and ffprobe have to be on the path. Nothing is sent to any device.

The video blurs thin lines: a full bond bar and some aptitude badges cannot be read from it,
although they can from a screenshot. Late trainings therefore lack partners here, so judge the
training advice of the second half on the device. `--stills` plays the recorder's screenshots
instead (frames.jsonl, frames/). They have the exact pixels, but only every one and a half
seconds: right for judging what a page reads, not for how often advice comes. Start the span before the page of interest,
the times inside a video file are only accurate to several seconds.
"""
import json
import os
import re
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TESTS = "capture_loop::worker::follow_replay::"
# The recorder starts a little after the time it notes.
LAG_MS = 700
COLOURS = {"b": "blue", "r": "red", "y": "yellow"}


def stamp_ms(text):
    """The same clock as the replay: milliseconds since the first of the month."""
    day, hour, minute = int(text[8:10]), int(text[11:13]), int(text[14:16])
    return ((day * 24 + hour) * 60 + minute) * 60_000 + round(float(text[17:23]) * 1000)


def clock(ms):
    return f"{ms // 3_600_000 % 24:02}:{ms // 60_000 % 60:02}:{ms // 1000 % 60:02}"


def played(run):
    """What the automatic career did, as (time, turn or None, action)."""
    actions, picker = [], None
    for line in (run / "events.jsonl").read_text(encoding="utf8").splitlines():
        event = json.loads(line)
        text, at = event["action_summary"], stamp_ms(event["time"]) + LAG_MS
        if m := re.search(r'action_key: "turn-(\d+)-action-(\d)"', text):
            actions.append((at, int(m[1]), ("train", int(m[2]))))
        elif m := re.search(r'action_key: "uaf-consult-.*-t(\d+)-rem\d-(\w+)-to-(\w+)-pre', text):
            actions.append((at, int(m[1]), ("consult", (m[2], m[3]))))
        elif event["scene"] == "cultivation_lobby" and "select turn option" in text:
            x, y = map(int, re.search(r"x: (\d+), y: (\d+)", text).groups())
            # The same button places as in the recorded lobby: 休息, 外出, 赛事.
            kind = "race" if x > 450 else "rest" if y < 1_080 else "outing"
            if actions and actions[-1][2] == (kind, None) and at - actions[-1][0] < 5_000:
                continue
            actions.append((at, None, (kind, None)))
        elif "visit infirmary" in text:
            actions.append((at, None, ("infirmary", None)))
        elif "select event option" in text:
            actions.append((at, None, ("event", tuple(map(int, re.search(r"x: (\d+), y: (\d+)", text).groups())))))
    return actions


def advised(state):
    """The advice in the words of `played`. The old snapshot had only the model's action."""
    follow = state["follow"] or {}
    if follow.get("phase") != "ready":
        return None
    if advice := follow.get("advice"):
        kind = {"tournament": "race"}.get(advice["kind"], advice["kind"])
        if kind == "consult":
            return kind, (advice["swaps"][0]["from"], advice["swaps"][0]["to"])
        return kind, advice["slot"] if kind in ("train", "event") else None
    if "advice" in follow or not state["advice"]:
        return None
    kind = state["advice"]["action"]["kind"]
    if m := re.fullmatch(r"train_(\d)(_xt\d)?", kind):
        return ("consult", None) if m[2] else ("train", int(m[1]))
    return kind, None


def turns_of(actions, turn_at):
    """Every turn ends with one action. The lobby's buttons do not say which turn it was."""
    out, last, done = [], 0, None
    for i, (at, turn, what) in enumerate(actions):
        if turn is None and what == done and turn_at(at) == last:
            continue  # the game was started again in the middle of this turn
        if turn is None:
            later = next((a[1] for a in actions[i + 1:] if a[1]), 99)
            turn = min(max(turn_at(at) or 0, last + (what[0] != "event")), later - (what[0] != "event"))
        if what[0] not in ("event", "consult"):
            last, done = turn, what
        out.append((at, turn, what))
    return out


def report(run, out):
    rows = []
    for line in out.read_text(encoding="utf8").splitlines():
        try:
            rows.append(json.loads(line))
        except ValueError:
            break  # still being written
    first, last = rows[0]["ms"], rows[-1]["ms"]
    turn_at = lambda ms: next((r["state"]["turn"] for r in reversed(rows) if r["ms"] <= ms), None)
    actions = [a for a in played(run) if first <= a[0] <= last]
    # One career: stop where the next one starts.
    top, end = 0, last
    for r in rows:
        turn = r["state"]["turn"] or top
        if turn < top - 5:
            end = r["ms"] - 1
            break
        top = max(top, turn)
    rows = [r for r in rows if r["ms"] <= end]
    actions = [a for a in turns_of([a for a in actions if a[0] <= end], turn_at) if a[2][0] not in ("event", "infirmary")]  # the advice only reminds of the infirmary
    pages = ("training", "cultivation_lobby")
    same, differ, silent, delays, left = [], [], [], [], []
    for turn in sorted({a[1] for a in actions}):
        for step, (_, _, what) in enumerate(a for a in actions if a[1] == turn):
            # A swap deals a new board, and the question starts over.
            part = [i for i, r in enumerate(rows) if r["state"]["turn"] == turn and r["state"]["scene"] in pages
                    and ((r["state"].get("board") or {}).get("swaps") or [0, step])[1] == step]
            hits = [i for i in part if advised(rows[i]["state"])]
            if not hits:
                wanted = [f"{m['code']}{m.get('slot', '')}" for i in part[-1:]
                          for m in (rows[i]["state"]["follow"] or {}).get("missing", []) if m["blocking"]]
                silent.append((turn, what, wanted))
                continue
            found = advised(rows[hits[-1]]["state"])
            carried = (rows[hits[-1]]["state"]["follow"].get("advice") or {}).get("carried")
            (same if found == what or found == ("consult", None) and what[0] == "consult" else differ).append(
                (turn, what, found, "carried" if carried else ""))
            start = rows[hits[0]]
            delays.append((start["wall"] - start["searched"], start["searched"]))
            gone = next((r for r in rows[part[-1] + 1:] if not advised(r["state"]) or r["state"]["turn"] != turn
                         or r["state"]["scene"] not in pages), None)
            if gone:
                left.append(gone["ms"] - rows[part[-1]]["ms"])
    advice_turns = {i[0] for i in same + differ}
    # Shown while the page of another turn was on screen.
    stale = sum(1 for r in rows if advised(r["state"]) and (r["state"]["follow"].get("turn") or r["state"]["turn"]) != r["state"]["turn"])
    gaps = sum(1 for a, b, c in zip(rows, rows[1:], rows[2:]) if advised(a["state"]) and not advised(b["state"])
               and advised(a["state"]) == advised(c["state"]) and a["state"]["turn"] == c["state"]["turn"])
    print(f"turns {len({a[1] for a in actions})}, with advice {len(advice_turns)}")
    print(f"decisions {len(actions)}: same {len(same)}, different {len(differ)}, no advice {len(silent)}")
    if delays:
        print("from the last needed picture to the advice, ms: reading median "
              f"{statistics.median(a for a, _ in delays):.0f} max {max(a for a, _ in delays)}, "
              f"search median {statistics.median(b for _, b in delays):.0f} max {max(b for _, b in delays)}")
    print(f"rows with advice of another turn {stale}, advice that blinked {gaps}")
    events, seen = 0, 0
    for before, now in zip(rows, rows[1:]):
        if now["state"]["scene"] == "event_choice" != before["state"]["scene"]:
            events += 1
            seen += bool((now["state"]["follow"] or {}).get("event"))
    print(f"event pages {events}, named on the first reading {seen}")
    kinds = {}
    for r in rows:
        if advice := (r["state"]["follow"] or {}).get("advice"):
            kinds.setdefault(advice["kind"], set()).add((r["state"]["turn"], r["state"]["scene"]))
    print("kinds of advice", {kind: len(where) for kind, where in sorted(kinds.items())})
    for title, items in (("different", differ), ("no advice", silent)):
        for item in items:
            print(" ", title, *item)


def main():
    args = sys.argv[1:]
    run = Path(args[0])
    if args[1] == "--report":
        return report(run, Path(args[2]))
    stills = args[1] == "--stills"
    if stills:
        del args[1]
    env = dict(os.environ, CURREN_FOLLOW_RUN=str(run), CURREN_FOLLOW_DATA=args[1], CURREN_FOLLOW_OUT=args[2],
               CURREN_FOLLOW_SPAN=args[3] if len(args) > 3 else "", RUST_MIN_STACK=str(16 << 20))
    subprocess.run(["cargo", "test", "--release", "-p", "uma-engine", "--lib", "--", "--ignored", "--exact",
                    TESTS + ("replay_recorded_screenshots" if stills else "replay_a_recorded_career")],
                   cwd=ROOT, env=env, check=True)
    report(run, Path(args[2]))


if __name__ == "__main__":
    main()
