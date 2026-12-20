"""Build the offline fourth-generation review from verified local records.

Only an offline AI-vs-AI example is exported. Do not include a simulator
snapshot, the future deck or the secret stone faces in the browser data.
"""
import argparse
from contextlib import contextmanager
import json
import math
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
RESULTS = ROOT / "reports/ai/round4"
REPORT = ROOT / "docs/AI-ROUND4.html"
TEMPLATE = Path(__file__).with_suffix(".html")
DEFAULT_EXE = ROOT / "target/release" / ("magician-simulator.exe" if os.name == "nt" else "magician-simulator")
HANDS = ("ordinary", "feint", "ignore")
LISTENERS = ("trust", "guard", "r3")
LEVELS = ("easy", "normal", "hard", "expert")


def load(name):
    return json.loads((RESULTS/name).read_text(encoding="utf-8"))


def decode(code):
    if code == 0:
        return {"type": "stop"}
    if 1 <= code <= 8:
        return {"type": "cast", "spell": code}
    if 9 <= code <= 12:
        return {"type": "take_secret", "index": code-9}
    if code == 13:
        return {"type": "next_round"}
    raise ValueError("Invalid action code")


@contextmanager
def simulator(exe):
    with subprocess.Popen([exe], text=True, encoding="utf-8",
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
        def invoke(op, **values):
            print(json.dumps(dict(op=op, **values)), file=process.stdin, flush=True)
            result = json.loads(process.stdout.readline())
            if "error" in result:
                raise ValueError(result["error"])
            return result

        try:
            yield invoke
        finally:
            process.stdin.close()
            if process.wait(timeout=15):
                raise RuntimeError("Simulator exited abnormally")


def frame(state):
    players = []
    for p in state["players"]:
        hand = [s for s in range(1, 9) for _ in range(p["hand"][s])]
        players.append(dict(hand=hand, hp=p["hp"], score=p["score"], secrets=len(p["secrets"])))
    return dict(players=players, round=state["round"], turn=state["turn"], winners=state["winners"],
                phase=state["phase"], deck=len(state["deck"]))


def replay(exe, sample):
    with simulator(exe) as sim:
        sim("reset", players=4, seed=sample["seed"])
        turn = 0
        for code in sample["history"]:
            turn = sim("step", seat=turn, action=decode(code))["turn"]
        start = sim("snapshot")
        assert turn == sample["actor"] and start["sequence"] == sample["seq"]
        opening = frame(start)
        assert [p["hp"] for p in opening["players"]] == sample["hp"]
        assert [p["score"] for p in opening["players"]] == sample["scores"]
        assert opening["players"][sample["target"]]["hand"] == sample["hand"]
        result = {}
        for listener in LISTENERS:
            branches = {}
            for name in HANDS:
                record = sample["branches"][listener][name]
                sim("restore", state=start)
                timeline = []
                before = start
                for code in record["actions"]:
                    seat = before["turn"]
                    sim("step", seat=seat, action=decode(code))
                    after = sim("snapshot")
                    mark = after["last_transition"]
                    assert mark["player"] == seat
                    loss = max(0, before["players"][seat]["hp"]-after["players"][seat]["hp"])
                    timeline.append(dict(frame(after), actor=seat, code=code,
                                         hit=mark.get("success"), loss=loss))
                    before = after
                assert timeline[-1]["winners"] == record["winner"]
                assert timeline[-1]["phase"] == "finished"
                if name != "ordinary":
                    assert timeline[0]["code"] == 1 and not timeline[0]["hit"]
                    assert timeline[1]["code"] == record["reply"]
                    assert timeline[0]["loss"] == record["damage"]
                branches[name] = dict(guess=record["guess"], reply=record["reply"], frames=timeline)
            assert branches["feint"]["frames"][0] == branches["ignore"]["frames"][0]
            if listener == "r3":
                assert branches["feint"] == branches["ignore"]
            result[listener] = branches
    return dict(opening=opening, actor=sample["actor"], target=sample["target"],
                seed=sample["seed"], seq=sample["seq"], branches=result)


def group(data, selected):
    result = dict(n=data["selected" if selected else "tested"])
    for listener in LISTENERS:
        row = data["listeners"][listener]
        impact = data["impacts"][listener]
        assert impact["better"] + impact["worse"] + impact["unchanged"] == result["n"]
        result[listener] = dict(shares=row["caller_share"], effect=row["outcome"]["mean"],
                                interval=row["outcome"]["simultaneous95"],
                                stopped=row["switched_away"],
                                gained=impact["deters_dragon_and_improves"])
    return result


def ratings(ratings_data, protocol, validation):
    tables = {}
    for n, lineup in protocol["lineups"].items():
        league = ratings_data[n]
        levels = []
        for level in LEVELS:
            key = lineup[level]
            estimate = league["versions"][key]
            rating = estimate["elo"]
            if level == "normal":
                assert key == league["closest"][level][0]["version"]
            else:
                assert key == league["fixed"][level]
            levels.append(dict(version=key, elo=rating, target=league["targets"].get(level, rating)))
        score = validation["primary"][n]
        assert all(a["elo"] < b["elo"] for a, b in zip(levels, levels[1:]))
        assert levels[2]["version"] == "r3"
        assert abs(levels[1]["target"] - (levels[0]["elo"]+levels[2]["elo"])/2) < 0.0002
        tables[n] = dict(levels=levels, share=score["share"], interval=score["simultaneous95"],
                         games=score["games"])
    assert set(tables) == {"2", "3", "4", "5"}
    return tables


def hiding(scores, audit):
    # Leave feints, reader, search budget and opponents unchanged within
    # each contrast. These deals were used for development only.
    keys = ("ordinary", "table", "learned", "both", "selective")
    tables = ("previous", "mixed", "ordinary", "misleading", "bluffers", "aware")
    measurements = {k: [scores["share"][k][t] for t in tables] for k in keys}
    assert all(math.isclose(scores["mean"][k], sum(row)/len(row))
               for k, row in measurements.items())
    order = ("primary/4", "stress/former_and_planners", "stress/unseen_preferences",
             "mixed/all_levels", "signals/hide_from_neighbors", "signals/hide_from_table",
             "signals/deceptive_mix")
    expert = [audit["groups"][name] for name in order]
    assert audit["games"] == sum(r["games"] for r in expert)
    assert all(math.isclose(r["enabled"]-r["disabled"], r["gain"], abs_tol=1e-12) for r in expert)
    return dict(games=scores["per_cell"], rows=measurements, expert=expert)


def build(exe):
    validation = load("validation.json")
    assert validation["primary_passed"] and validation["ladder_passed"]
    checks = validation["paired_calls"]
    assert math.isclose(checks["enabled_share"]-checks["disabled_share"],
                        checks["caller"]["change_per_game"], abs_tol=1e-12)
    practical = {key: checks[key] for key in ("games", "affected", "caller_gains", "caller_losses",
                                               "caller_unchanged", "caller", "next", "others")}
    assert sum(practical[k] for k in ("caller_gains", "caller_losses", "caller_unchanged")) == practical["affected"]
    bluff = load("bluff.json")
    return dict(replay=replay(exe, load("dragon-example.json")), matches=bluff["matches"],
                selected=group(bluff, True), eligible=group(bluff["all_eligible"], False),
                practical=practical, hiding=hiding(load("development/combined.json"), load("hiding.json")),
                candidates=load("calibration.json")["eligible"],
                tables=ratings(load("ratings.json"), load("protocol.json"), validation))


def render(data):
    template = TEMPLATE.read_text(encoding="utf-8")
    assert template.count("/*DATA*/") == 1
    content = json.dumps(data, allow_nan=False, separators=(",", ":")).replace("<", r"\u003c")
    return template.replace("/*DATA*/", content)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", type=Path, default=DEFAULT_EXE)
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    result = render(build(args.exe))
    if args.check:
        if result != REPORT.read_text(encoding="utf-8"):
            raise SystemExit("The review does not reproduce the recorded matches")
    else:
        REPORT.write_text(result, encoding="utf-8", newline="\n")
    print("Verified the review data and all nine branches of the recorded match.")


if __name__ == "__main__":
    main()
