"""Recompute the exploratory four-seat comparisons. These deals are not holdouts."""
import argparse
import gzip
import itertools
import json
from pathlib import Path
import shutil

import numpy as np

from calibrate import ROOT
from corpus import SOURCES
from defense import read, with_selection
import intervention


BASE = ROOT / "development"
MATCHES = ("ablate13", "split14", "conceal", "scale1", "veil")
POOLS = ("q6", "q5", "pop")
CALLERS = ("hold", "trial4")


def path(tag):
    return BASE / (tag + ".jsonl.gz")


def archive(runs):
    names = list(MATCHES)
    names.extend(f"back-{p}" for p in POOLS)
    for pool in (*POOLS, "q7"):
        names.extend([f"info2-{pool}", f"context-{pool}"])
        for caller in CALLERS:
            if pool != "q7" or caller != "hold":
                names.append(f"{caller}-{pool}-int")
    for name in names:
        target = path(name)
        if target.exists():
            continue
        src = runs / f"{name}.jsonl"
        with src.open("rb") as source, gzip.GzipFile(target, "xb", mtime=0) as stream:
            shutil.copyfileobj(source, stream)


def paired(x):
    se = x.std(ddof=1)/len(x)**.5
    return dict(mean=float(x.mean()), se=float(se))


def rotated(source):
    trials = read(path(source))
    rows = trials[:6]
    names = rows[0]["job"]["policies"]
    assert len(set(names)) == 4
    signatures = [tuple(r["job"]["policies"]) for r in rows]
    assert set(signatures) == {(names[0], *others) for others in itertools.permutations(names[1:])}
    first = rows[0]["job"]["seed"]
    blocks = []
    for i, row in enumerate(rows):
        values = np.asarray(row["blocks"])
        assert first + i * len(values) == row["job"]["seed"]
        assert len(values)*4 == row["job"]["games"] == rows[0]["job"]["games"]
        assert np.allclose(values.sum(1), 1.)
        blocks.append(values[:, [signatures[i].index(p) for p in names]])
    pooled = np.concatenate(blocks)
    comparison = {p: dict(share=paired(values), change=paired(values-pooled[:, 0]))
                  for p, values in zip(names, pooled.T)}
    result = dict(matches=len(pooled)*4, deals=len(pooled), policies=comparison)
    if source == "conceal":
        against = trials[6:]
        assert len(against) == 3 and len({r["job"]["seed"] for r in against}) == 1
        assert all(r["job"]["policies"][1:] == ["r3"]*3 for r in against)
        reference = np.asarray(against[0]["blocks"])[:, 0]
        result["previous_expert"] = {
            r["job"]["policies"][0]: dict(matches=r["job"]["games"], share=r["shares"][0],
                                         change=paired(np.asarray(r["blocks"])[:, 0]-reference))
            for r in against}
    return result


def information():
    rows = [r for pool in (*POOLS, "q7") for r in read(path(f"info2-{pool}"))]
    assert len({r[0] for r in rows}) == len(rows) == 4*720
    report = dict(matches=len(rows), actions=sum(r[1] for r in rows), strengths={})
    for i, strength in enumerate((.002, .0055, .011)):
        measurements = [r[2][i] for r in rows]
        count = sum(r["changed"] for r in measurements)
        averages = {key: sum(r[key] for r in measurements)/count for key in measurements[0]
                    if key != "changed"}
        delta = np.array([r["modified_log_gain"]-r["base_log_gain"] for r in measurements])
        report["strengths"][str(strength)] = dict(changed=count, conditional=averages,
                                                  log_gain_per_game=paired(delta))
    return report


def decisions():
    result = {}
    for caller in CALLERS:
        paths = [path(f"{caller}-{pool}-int") for pool in POOLS]
        records = [intervention.read(p) for p in paths]
        result[caller] = intervention.analyze(records)
    return result


def defense():
    rows = [r for p in POOLS for r in read(path(f"context-{p}"))]
    matches = sum(SOURCES[f"{p}-test"].games for p in POOLS)
    selected = {}
    for caller in CALLERS:
        result = with_selection(rows, matches, [path(f"{caller}-{p}-int") for p in POOLS])
        selected[caller] = result.pop("selective")
    return dict(broad=result, selective=selected)


def backfire():
    # At one HP, deliberately ending the round can deny a rival the
    # three-point bonus. The estimate that selected these tries is noisy.
    # Compare actual match outcomes, including a full replay after the miss.
    matches = eligible = 0
    selected = []
    for name in POOLS:
        rows = read(path(f"back-{name}"))
        info = rows.pop()
        assert len(rows) == info["selected"] <= info["eligible"]
        matches += info["matches"]
        eligible += info["eligible"]
        for row in rows:
            lost = row["backfire"]
            assert row["gain"] > 0. and row["hp"][row["actor"]] == 1
            assert lost["round"]["gains"][row["actor"]] == 0 and not lost["terminal"]
            assert lost["round"]["steps"] == 1
        selected.extend(rows)
    outcomes = {label: sum(row[label]["caller"] for row in selected)
                for label in ("ordinary", "backfire")}
    return dict(matches=matches, eligible=eligible, selected=len(selected), wins=outcomes)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--archive", type=Path, help="copy compact development logs once")
    args = ap.parse_args()
    if args.archive:
        BASE.mkdir(parents=True, exist_ok=True)
        archive(args.archive)
    result = {"rotations": {name: rotated(name) for name in MATCHES},
              "information": information(), "callers": decisions(), "listener": defense(),
              "other_known_misses": backfire()}
    out = BASE/"analysis.json"
    text = json.dumps(result, ensure_ascii=False, allow_nan=False, indent=2)+"\n"
    if args.archive:
        out.write_text(text, encoding="utf-8")
    elif json.loads(text) != json.loads(out.read_text(encoding="utf-8")):
        raise ValueError("development results differ")
    print("Verified development comparisons, separate from the promotion results.")


if __name__ == "__main__":
    main()
