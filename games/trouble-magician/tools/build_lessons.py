"""Export just the participant snapshots for web/lessons.html (offline)."""
import argparse
import json
import os
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "web/src/positions.json"
BINARY = ROOT / "target/release/examples" / ("lesson_cases.exe" if os.name == "nt" else "lesson_cases")
# game / sequence, page anchor, alternatives in board order. Conceal the
# choice in the UI until the player has given an answer.
EXERCISES = [
    ((6, 82), "score", [7, 8, 0]),
    ((7, 47), "listen", [6, 7]),
    ((0, 27), "chain", [6, 7, 8]),
    ((0, 34), "health", [5, 8]),
    ((8, 39), "echo", [4, 7]),
    ((2, 13), "mirror", [2, 8]),
    ((11, 76), "eighth", [4, 7]),
    ((34, 109), "gift", [6, 7, 8]),
    ((38, 86), "tie", [2, 3, 4]),
    ((80, 48), "roll", [1, 3, 8]),
    ((72, 63), "survive", [1, 2]),
    ((15, 71), "extra", [4, 5, 6]),
    ((62, 18), "again", [7, 8, 0]),
    ((59, 4), "fork", [4, 6, 7, 8]),
    ((4, 92), "chorus", [7, 8, 0]),
    ((53, 22), "frost", [6, 7, 8, 0]),
    ((4, 6), "even", [4, 5, 6, 8]),
]


def build(exe):
    keys = ",".join(f"{i}/{seq}" for (i, seq), _, _ in EXERCISES)
    out = subprocess.check_output([exe, str(1 + max(k[0] for k, _, _ in EXERCISES)), "0", keys])
    rows = {}
    for line in out.splitlines():
        data = json.loads(line)
        game, lesson = data["game"], data["lesson"]
        key = (data["example"], game["sequence"])
        seat = game["turn"]
        assert seat == game["viewer"] == lesson["seat"]
        assert lesson["sequence"] == game["sequence"]
        assert not ({"seed", "rng", "deck", "secret_pool"} & game.keys())
        assert game["players"][seat]["hand"] is None
        assert all(p["secrets"] is None for i, p in enumerate(game["players"]) if i != seat)
        assert all(e["round"] == game["round"] for e in game["events"])
        last = game["last_transition"]["action"]
        if last["type"] == "cast":
            assert game["events"][-1]["spell"] == last["spell"]
        else:
            assert game["events"][-1]["kind"] == last["type"]
        assert key not in rows
        rows[key] = (game, lesson)
    simulated = []
    for key, anchor, choices in EXERCISES:
        game, lesson = rows[key]
        assert set(choices) <= {v["spell"] for v in lesson["analysis"]["lines"]}
        assert lesson["action"].get("spell", 0) in choices
        simulated.append(dict(id=anchor, game=game, lesson=lesson, choices=choices))
    positions = simulated[:5]
    # A participant's opening view. Contains no session, student hand, own
    # secret faces, random seed, or reply taken from an actual opponent.
    opening = json.loads((ROOT / "tests/fixtures/dream-opening.json").read_bytes())
    assert opening["players"][0]["hand"] is None
    assert not opening["sequence"] and not opening["events"]
    viewer = exe.with_name("lesson_view"+exe.suffix)
    lesson = json.loads(subprocess.check_output([viewer], input=(json.dumps([opening])+"\n").encode()))
    assert lesson["analysis"]["initial"] == lesson["action"]["spell"] == 3
    assert lesson["analysis"]["signals"]["states"][5]["spell"] == 6
    positions.append(dict(id="dream", game=opening, lesson=lesson, choices=[3, 5, 6]))
    # Preserve the exact order of observations. Only the last view needs
    # an event list for presentation. No room metadata is used.
    history = json.loads((ROOT/"tests/fixtures/two-hearts.json").read_bytes())
    for sequence, g in enumerate(history):
        assert set(g) == set(opening)
        assert g["sequence"] == sequence and g["viewer"] == 0
        assert g["players"][0]["hand"] is None and g["players"][0]["secrets"] == []
        assert all(p["secrets"] is None for p in g["players"][1:])
    end = history[-1]
    lesson = json.loads(subprocess.check_output([viewer], input=(json.dumps(history)+"\n").encode()))
    assert end["turn"] == 0 and end["players"][0]["hp"] == 2
    assert lesson["action"]["spell"] == 1
    assert lesson["hands"][0]["stones"] == [1, 4, 6, 6, 8]
    positions.append(dict(id="sprint", game=end, lesson=lesson, choices=[1, 4, 6, 8]))
    # Keep the original question numbers and links stable.
    mirror = simulated[5]
    a = mirror["lesson"]["analysis"]
    assert mirror["id"] == "mirror" and a["initial"] == 8
    assert mirror["lesson"]["action"]["spell"] == 2
    listener = next(p for p in a["discretion"]["listeners"] if p["seat"] == 2)
    assert listener["without"] == 8
    swap = next(q for q in listener["swaps"] if q["stone"] == 2)
    assert len(swap["alternatives"]) == 6
    assert all(v["chosen"] > listener["visible"][2] for v in swap["alternatives"])
    by_id = {p["id"]: p["lesson"]["analysis"] for p in simulated}
    again, fork = (by_id[k]["revisit"] for k in ("again", "fork"))
    assert again["carried"]["spell"] == 7 and again["tests"]["hand"]["spell"] == 8
    assert by_id["again"]["confidence"]["earlier"]
    assert by_id["even"]["confidence"]["stone"] == 4
    points = by_id["even"]["confidence"]["points"]
    assert all(p["values"][4] == max(x for x in p["values"] if x is not None) for p in points)
    assert [p["spell"] for p in points if p["discretion"]] == [5, 5]
    assert again["spell"] == again["advised"] == 7 and again["expected"]["spell"] == 8
    assert again["tests"]["hand"]["spell"] == 8 and again["tests"]["scope"]["spell"] == 7
    assert fork["secret"] == 5 and fork["expanded"] and fork["expected"]["spell"] == 4
    assert fork["tests"]["scope"]["spell"] == 4 and "hand" not in fork["tests"]
    song, frost = (by_id[k] for k in ("chorus", "frost"))
    song = song["signals"]
    assert song["states"][7]["spell"] == song["states"][5]["spell"] == 8
    assert song["sequence"]["first"]["spell"] == 8 and song["sequence"]["quiet"]["spell"] == 0
    more = next(t for t in frost["tests"] if t["kind"] == "health" and t["seat"] == 1)
    assert more["hp"] == 3 and more["spell"] == 6 and .018 < more["values"][6]-more["values"][7] < .019
    positions.extend(simulated[5:])
    # Paired exercises keep the entire legal menu. No part of the initial
    # download identifies which candidate was eventually considered.
    pair = list(map(json.loads, subprocess.check_output([exe, "--edges"]).splitlines()))
    assert len(pair) == 2
    for key, case in zip(("near", "far"), pair):
        game, lesson = case["game"], case["lesson"]
        viewer = game["viewer"]
        assert viewer == game["turn"] == lesson["seat"]
        assert game["players"][viewer]["hand"] is None
        assert all(p["secrets"] is None for i, p in enumerate(game["players"]) if i != viewer)
        assert all(e["round"] == game["round"] for e in game["events"])
        assert not ({"seed", "rng", "deck", "secret_pool"} & game.keys())
        choices = [a["spell"] for a in game["legal_actions"]]
        assert choices == list(range(1, 9))
        check = lesson["analysis"]["misdirection" if key == "near" else "declined"]
        assert all(check["checks"]) == (key == "near")
        positions.append(dict(id=key, game=game, lesson=lesson, choices=choices))
    assert len({q["id"] for q in positions}) == len(positions)
    # Keep even the downloaded question free of advice until the student
    # answers. Vite emits one lazy, content-hashed module per answer.
    def encode(value):
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False)+"\n"

    answers = TARGET.parent / "answers"
    files, questions = {}, []
    for p in positions:
        data = p["lesson"]
        assert data["sequence"] == p["game"]["sequence"] and data["seat"] == p["game"]["turn"]
        questions.append(dict(p, lesson={"physical": data["physical"]}))
        files[answers / (p["id"]+".json")] = encode(data)
    return {TARGET: encode(questions), **files}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=BINARY)
    parser.add_argument("--check", action="store_true", help="verify checked-in snapshots without writing")
    args = parser.parse_args()
    result = build(args.exe)
    stale = set((TARGET.parent/"answers").glob("*.json")) - result.keys()
    if stale:
        raise SystemExit(f"Unreferenced answers: {sorted(stale)}")
    for path, text in result.items():
        if path.exists() and path.read_text(encoding="utf-8") == text:
            continue
        if args.check:
            raise SystemExit(f"{path.name} differs. Inspect policy changes before refreshing.")
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding="utf-8")
    print(f"{len(result)-1} positions · {TARGET.name} · {len(result[TARGET].encode('utf-8'))} bytes before answers")
