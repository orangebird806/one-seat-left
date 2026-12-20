"""Interpolate match-share Elo, keeping the preselected reference pool fixed.

All challengers are evaluated against anchors, not against each other. Conditional
fits avoid moving the Easy and Hard endpoints while screening for their midpoint.
The new expert is rated separately and never sets the normal difficulty.
Each deal contributes one rotation block. Variance is clustered by whole deals.
"""
import argparse
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
import json
import math

import numpy as np

from calibrate import ROOT, ANCHORS, GRID, GAPS, DENSE, FINE, HISTORICAL, OLD_NETS, SLOW
from rating import SCALE, fit, logistic, read

STANDARD = ["grid","neural","legacy","legacy-all","gaps","dense","regional","fine"]
LOCK = Path("models/round4/levels.json")
HARD = "r3"
EXPERT = "expectimax-v4"
ELIGIBLE = set(GRID + GAPS + DENSE + FINE + HISTORICAL + SLOW + OLD_NETS +
               ["planner-v1","planner-v3","tactician-v1"])


@dataclass
class Rating:
    score: float
    independent: float
    gradient: np.ndarray
    games: int


def against(rows, anchors):
    # R_challenger enters every row with coefficient +1.
    b=np.array([ANCHORS.index(r["b"]) for r in rows])
    offset=np.array([math.log(r["layout"].count("a")/r["layout"].count("b"))
                     for r in rows])-anchors[b]/SCALE
    size=np.array([len(r["shares"]) for r in rows])
    wins=sum(r["shares"].sum() for r in rows)
    if wins<=0 or wins>=size.sum():
        raise ValueError(f'{rows[0]["a"]} has no finite rating against these opponents')
    lo,hi=-35.,35.
    for _ in range(52):
        mid=(lo+hi)/2.
        if logistic(mid+offset)@size<wins:
            lo=mid
        else:
            hi=mid
    p=logistic(mid+offset)
    info=size*p*(1-p)
    gradient=np.bincount(b,weights=info,minlength=len(anchors))/info.sum()
    scatter=sum(len(r["shares"])*np.var(r["shares"],ddof=1) for r in rows)
    variance=scatter*(SCALE/info.sum())**2
    return Rating(mid*SCALE,variance,gradient,
                  sum(len(r["layout"])*len(r["shares"]) for r in rows))


def scores(records):
    reference=[]
    extra=defaultdict(list)
    for row in records:
        if row["a"] in ANCHORS and row["b"] in ANCHORS:
            reference.append(row)
        else:
            extra[row["a"]].append(row)
    base,cov=fit(reference,ANCHORS)
    estimates={}
    for i,a in enumerate(ANCHORS):
        games=sum(len(r["layout"])*len(r["shares"]) for r in reference if a in (r["a"],r["b"]))
        estimates[a]=Rating(base[i],0.,np.eye(len(base))[i],games)
    for a,rows in extra.items():
        estimates[a]=against(rows,base)
    return estimates,cov


def uncertainty(cov, estimate, endpoint, fraction):
    change=estimate.gradient-fraction*endpoint.gradient
    return math.sqrt(estimate.independent+fraction**2*endpoint.independent+change@cov@change)


def files(stages):
    return [ROOT / (stage + ".jsonl.gz") for stage in stages]


def rank(estimate, target):
    return sorted((abs(r.score-target),name) for name,r in estimate.items() if name in ELIGIBLE)


def report(rows):
    data={}
    for n in sorted(rows):
        estimates,cov=scores(rows[n])
        hard = estimates[HARD]
        target = hard.score/2
        result = dict(versions={}, fixed=dict(easy=ANCHORS[0], hard=HARD, expert=EXPERT),
                      targets=dict(normal=round(1000+target,4)), closest={})
        for name,r in estimates.items():
            result["versions"][name]=dict(elo=round(1000+r.score,4),games=r.games,
                                          se=round(uncertainty(cov,r,hard,0.),4))
        ordered = rank(estimates, target)
        result["closest"]["normal"] = [
            dict(version=a, delta=round(estimates[a].score-target,4),
                 se_delta=round(uncertainty(cov,estimates[a],hard,.5),4))
            for gap,a in ordered[:8]]
        data[n]=result
    return data


def locked_levels(data):
    levels = {}
    for n, d in data.items():
        normal = d["closest"]["normal"][0]["version"]
        ids = dict(easy=ANCHORS[0], normal=normal, hard=HARD)
        levels[str(n)] = dict(
            versions=ids,
            elo={k: d["versions"][v]["elo"] for k, v in ids.items()},
            normal_target=d["targets"]["normal"],
            se_delta=d["closest"]["normal"][0]["se_delta"])
    assert set(levels) == {"2", "3", "4", "5"}
    return dict(candidates=len(ELIGIBLE), players=levels)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("step", choices=["freeze", "report"])
    p.add_argument("--out", type=Path)
    args = p.parse_args()
    stages = ["reference", *STANDARD]
    if args.step == "report":
        stages.insert(1, "expert-reference")
    data = report(read(files(stages)))
    levels = locked_levels(data)
    out = args.out or (LOCK if args.step=="freeze" else ROOT/"ratings.json")
    payload = levels if args.step=="freeze" else data
    if args.step == "report" and levels != json.loads(LOCK.read_text()):
        raise ValueError("The published easy, normal or hard difficulty changed")
    if out.exists():
        if json.loads(out.read_text()) != json.loads(json.dumps(payload)):
            raise ValueError(f"Refusing to overwrite {out}")
    else:
        with out.open("x", encoding="utf-8") as f:
            print(json.dumps(payload, indent=2, allow_nan=False), file=f)
    for n, info in data.items():
        print(n, levels["players"][str(n)], info["versions"].get(EXPERT, ""))


if __name__=="__main__":
    main()
