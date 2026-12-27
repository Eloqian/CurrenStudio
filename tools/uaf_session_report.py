"""Summarize local UAF action frames without treating advice or contact as a receipt."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from pathlib import Path


def read_segment(path):
    model = json.loads((path / "models.json").read_text(encoding="utf-8"))
    with (path / "events.jsonl").open(encoding="utf-8") as file:
        for i, line in enumerate(file, 1):
            row = json.loads(line)
            row["segment"] = path.name
            row["line"] = i
            row["model"] = model
            yield row


def evidence(events):
    rows = []
    turns = defaultdict(lambda: dict(advice=set(), routes=set(), receipts=[], actions=[]))
    gaps = []
    pending = {}
    for ev in events:
        segment = ev["segment"]
        turn = ev.get("turn")
        advice = ev.get("advice") or {}
        route = ev.get("action_source")
        adapter = advice.get("source")
        source = advice.get("engine")
        action = ev.get("intent") or {}
        key = action.get("action_key")
        receipt = ev.get("receipt") or {}
        if ev.get("image_error") or ev.get("incomplete_from") is not None:
            gaps.append([segment, ev["line"], ev.get("incomplete_from"), ev.get("image_error")])
        # This is an observation of advice. Do not infer an action from it.
        if turn and source:
            turns[turn]["advice"].add(source)
        if receipt:
            previous = pending.pop(receipt["action_key"], None)
            if previous is not None:
                previous["receipt_frame"] = ev["frame_id"]
                previous["receipt_segment"] = segment
                previous["receipt_image"] = ev.get("image")
                if previous["turn"]:
                    turns[previous["turn"]]["receipts"].append(receipt["kind"])
            else:
                gaps.append([segment, ev["line"], "unpaired receipt", receipt["kind"]])
        if not ev.get("dispatch"):
            continue
        model = ev["model"]
        sha = None
        if route == "onnx":
            sha = model.get("breeder")
            if not sha:
                gaps.append([segment, ev["line"], "ONNX identity unknown", source])
        item = dict(segment=segment, line=ev["line"], frame=ev["frame_id"], time_ms=ev["time_ms"],
                    turn=turn, revision=ev.get("revision"), scene=ev["scene"], dispatch=ev["dispatch"],
                    image=ev.get("image"), route=route, advice=source, adapter=adapter, model_sha256=sha,
                    advised_action=(advice.get("action") or {}).get("label"), action=action.get("kind"),
                    reason=action.get("reason"), consumable=action.get("consumable"),
                    key=key, receipt_segment=None, receipt_frame=None, receipt_image=None)
        rows.append(item)
        if ev["dispatch"] in ("sent", "possible_contact") and key:
            if key in pending:
                gaps.append([segment, ev["line"], "duplicate pending", key])
            pending[key] = item
        if turn and ev["dispatch"] == "sent":
            if route:
                turns[turn]["routes"].add(route)
            turns[turn]["actions"].append(action.get("reason"))
    by_turn = []
    for turn, summary in sorted(turns.items()):
        by_turn.append(dict(turn=turn, advice=sorted(summary["advice"]), routes=sorted(summary["routes"]),
                            receipts=summary["receipts"], sent_count=len(summary["actions"])))
    return dict(turns=by_turn,
                route_counts=dict(Counter(r["route"] for r in rows if r["route"] and r["dispatch"]=="sent")),
                incomplete=gaps, unconfirmed=list(pending), actions=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("segments", nargs="+", type=Path, help="one career, in chronological order")
    parser.add_argument("--out", required=True, type=Path)
    opts = parser.parse_args()
    data = evidence(ev for path in opts.segments for ev in read_segment(path))
    opts.out.mkdir(parents=True, exist_ok=True)
    (opts.out / "summary.json").write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
    for name in ["actions", "turns"]:
        if data[name]:
            with (opts.out / (name + ".csv")).open("w", encoding="utf-8-sig", newline="") as f:
                out = csv.DictWriter(f, fieldnames=list(data[name][0]))
                out.writeheader()
                out.writerows(data[name])
    print(json.dumps(dict(turns=len(data["turns"]), dispatches=len(data["actions"]),
                          gaps=len(data["incomplete"]), unconfirmed=len(data["unconfirmed"]),
                          routes=data["route_counts"])))


if __name__ == "__main__":
    main()
