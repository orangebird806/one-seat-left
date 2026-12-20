"""Summarize paired round interventions. Never select a move using private labels."""
from collections import defaultdict
import argparse
import json
import math
from pathlib import Path


def summary(rows):
    if not rows:
        return None

    def mean(fn, seq=rows):
        return sum(fn(r) for r in seq) / len(seq) if seq else None

    def own_change(r):
        return r["forced"][0]-r["usual"][0]

    delta = mean(own_change)
    groups = defaultdict(float)
    for r in rows:
        groups[r["seed"]] += own_change(r)-delta
    g = len(groups)
    # One natural match can yield multiple correlated intervention states.
    se = math.sqrt(sum(t*t for t in groups.values())*g/(g-1))/len(rows) if g>1 else None
    alive = [r for r in rows if r["signal"]]
    return dict(states=len(rows), matches=g, survived=len(alive),
                guess_neutral=mean(lambda r:r["no_signal"][0],alive),
                guess_signal=mean(lambda r:r["signal"][0],alive),
                cast_neutral=mean(lambda r:r["no_signal"][1]==r["spell"],alive),
                cast_signal=mean(lambda r:r["signal"][1]==r["spell"],alive),
                switched_away=sum(r["no_signal"][1]==r["spell"] and r["signal"][1]!=r["spell"] for r in alive),
                usual=mean(lambda r:r["usual"][0]), forced=mean(lambda r:r["forced"][0]),
                delta=delta, cluster_se=se,
                next_seat_share_delta=mean(lambda r:r["forced"][1]-r["usual"][1]))


def analyze(src):
    with src.open() as f:
        rows=[json.loads(line) for line in f]
    results={}
    for group,chosen in [
            ("dragon", [r for r in rows if r["spell"]==1]),
            ("other", [r for r in rows if r["spell"]!=1])]:
        for tag, select in [
                ("all",lambda r:True), ("round_threat",lambda r:r["legal_kill"]),
                ("match_threat",lambda r:r["can_win"]),
                ("safe_match_threat",lambda r:r["can_win"] and r["hp"][0]>(3 if r["spell"]==1 else 1)),
                ("last_card", lambda r:r["stones"][1]==1)]:
            results[group+"_"+tag]=summary([r for r in chosen if select(r)])
    return results


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("files",nargs="+",type=Path)
    args=p.parse_args()
    print(json.dumps({path.stem:analyze(path) for path in args.files},indent=2))
