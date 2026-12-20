"""Clustered, paired estimates for the actions the expert actually selects.

One entry per selected position contains all branches and listeners. Resample
whole deals within each source of positions, including the unselected deals.
The comparison is conditional on selection and these particular listeners.
"""
import argparse
from collections import Counter, defaultdict
import gzip
import json
import math
from pathlib import Path

import numpy as np

LISTENERS = ("trust", "guard", "r3")
BRANCHES = ("ordinary", "feint", "ignore")
TESTS = ("outcome", "information", "reply")
REP = 30000
SEED = 665481


def read(path):
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as fp:
        rows = [json.loads(s) for s in fp]
    info = rows.pop()
    assert info["selected"] <= info["eligible"]
    assert len(rows) == (info["eligible"] if info.get("all_positions") else info["selected"])
    assert sum(r.get("chosen", True) for r in rows) == info["selected"]
    keys = set()
    for r in rows:
        key = (r["seed"], r["seq"])
        assert key not in keys
        keys.add(key)
        assert len(r["history"]) == r["seq"]
        assert r["target"] == (r["actor"]+1) % 4
        assert r["hp"][r["actor"]] > 3 and 1 in r["hand"]
        assert 2 <= r["usual_action"] <= 8
        assert set(r["branches"]) == set(LISTENERS)
        for name, branches in r["branches"].items():
            assert branches["ordinary"]["actions"][0] == r["usual_action"]
            assert branches["feint"]["damage"] == branches["ignore"]["damage"]
            assert 1 <= branches["feint"]["damage"] <= 3
            for kind in BRANCHES:
                rec = branches[kind]
                if kind != "ordinary":
                    assert rec["actions"][:2] == [1, rec["reply"]]
                assert rec["winner"]
                for role, seat in (("caller", r["actor"]), ("target", r["target"])):
                    assert math.isclose(rec[role], int(seat in rec["winner"])/len(rec["winner"]))
    return rows, info


def difference(branches, metric):
    a = branches["feint"]
    if metric == "reply":
        return float(branches["ignore"]["reply"] == 1) - float(a["reply"] == 1)
    baseline = branches["ordinary" if metric == "outcome" else "ignore"]
    return a["caller"] - baseline["caller"]


def paired_effect(sources, listener, metric, rng, reps=REP):
    """Bootstrap a ratio of totals, stratified on the source of the histories."""
    totals = np.zeros((reps, 2))
    observed = np.zeros(2)
    for rows, info in sources:
        by_deal = defaultdict(list)
        for r in rows:
            by_deal[r["seed"]].append(difference(r["branches"][listener], metric))
        hist = Counter((len(v), round(sum(v), 12)) for v in by_deal.values())
        games = info["matches"]
        hist[(0, 0)] += games - len(by_deal)
        assert min(hist.values()) >= 0
        vals = np.array(list(hist.keys()), dtype=float)
        counts = np.array(list(hist.values()))
        observed += counts @ vals
        totals += rng.multinomial(games, counts / games, size=reps) @ vals
    if not observed[0]:
        return None
    good = totals[:, 0] > 0
    boot = totals[good, 1] / totals[good, 0]
    q = .025/(len(LISTENERS)*len(TESTS))
    return {"mean": observed[1]/observed[0], "se": float(boot.std(ddof=1)),
            "ci95": np.quantile(boot, [.025, .975]).tolist(),
            "simultaneous95": np.quantile(boot, [q, 1.-q]).tolist()}


def analyze(sources):
    rng = np.random.default_rng(SEED)
    rows = [r for group, _ in sources for r in group]
    ids = {(r["seed"], r["seq"]) for r in rows}
    assert len(ids) == len(rows)
    assert len({r["seed"] for r in rows}) == sum(len({r["seed"] for r in group}) for group, _ in sources)
    result = {"matches": sum(s["matches"] for _, s in sources),
              "eligible": sum(s["eligible"] for _, s in sources), "selected": len(rows),
              "selected_matches": len({r["seed"] for r in rows}),
              "checked_embedded": all(s["checked_embedded"] for _, s in sources),
              "bootstrap_seed": SEED, "replicates": REP, "comparisons": len(TESTS)*len(LISTENERS),
              "listeners": {}}
    if any(s.get("all_positions") for _, s in sources):
        assert all(s["all_positions"] for _, s in sources)
        result["tested"] = result.pop("selected")
        result["matches_with_cases"] = result.pop("selected_matches")
        result["selected"] = sum(s["selected"] for _, s in sources)
        result["selected_matches"] = len({r["seed"] for r in rows if r["chosen"]})
    if not rows:
        return result
    for listener in LISTENERS:
        obs = [r["branches"][listener] for r in rows]
        summary = {
            "caller_share": {k: sum(r[k]["caller"] for r in obs)/len(obs) for k in BRANCHES},
            "target_share": {k: sum(r[k]["target"] for r in obs)/len(obs) for k in BRANCHES},
            "target_dragon": {k: sum(r[k]["reply"] == 1 for r in obs) for k in ("feint", "ignore")},
            "switched_away": sum(r["ignore"]["reply"] == 1 and r["feint"]["reply"] != 1 for r in obs),
            "switched_to": sum(r["ignore"]["reply"] != 1 and r["feint"]["reply"] == 1 for r in obs),
            "immediate_in_all": sum(all(r[k]["terminal"] for k in BRANCHES) for r in obs),
        }
        summary.update({metric: paired_effect(sources, listener, metric, rng) for metric in TESTS})
        result["listeners"][listener] = summary
    result["sources"] = [dict(info, selected_matches=len({r["seed"] for r in group if r.get("chosen", True)}))
                         for group, info in sources]
    return result


def example(sources):
    """Choose one easily replayed *illustration*, separate from estimation.

    The listener wins by calling the dragon when ignoring the declaration
    or using the guard, but yields the game to the caller when fooled.
    Prefer an immediate finish and then the earliest seed, without sorting
    on predicted confidence or any model selection statistic.
    """
    def illustrates(row):
        if not row.get("chosen", True):
            return False
        a, b = row["actor"], row["target"]
        trust = row["branches"]["trust"]
        guard = row["branches"]["guard"]["feint"]
        return (trust["ordinary"]["winner"] == trust["ignore"]["winner"] == [b]
                and trust["ignore"]["reply"] == 1 and trust["feint"]["reply"] != 1
                and trust["feint"]["winner"] == [a]
                and guard["reply"] == 1 and guard["winner"] == [b])

    def order(row):
        response = row["branches"]["trust"]["ignore"]
        return (response["actions"] != [1, 1], row["seed"], row["seq"])

    choices = [row for rows, _ in sources for row in rows if illustrates(row)]
    if not choices:
        raise ValueError("no complete win, misdirection and defense example")
    return min(choices, key=order)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("records", type=Path, nargs="+")
    p.add_argument("--out", type=Path)
    p.add_argument("--example", type=Path, help="also save a case for tests/dragon_replay.py")
    args = p.parse_args()
    sources = [read(path) for path in args.records]
    report = analyze(sources)
    text = json.dumps(report, indent=2)+"\n"
    if args.out:
        args.out.write_text(text, encoding="utf-8")
    else:
        print(text, end="")
    if args.example:
        args.example.write_text(json.dumps(example(sources), indent=2)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
