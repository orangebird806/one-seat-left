"""Seat-rotated match-share ratings for 2 to 5 players.

A lineup contains two policies. If m of n seats play A, its total winner share
has expectation logistic((R_A-R_B) * ln(10)/400 + ln(m/(n-m))). For n=2 this
is ordinary Elo. Split victories are fractional. Repeated seats are a team
only for this statistic, the game itself remains strictly individual.
"""
import argparse
from workload import WORKERS
from collections import defaultdict
import gzip
import itertools
import json
import math
from pathlib import Path
import results
import time

import numpy as np

ANCHORS = ["apprentice-v2", "retry-2", "retry-5",
           "memory-10", "memory-20", "memory-40", "memory-100",
           "blend-10", "blend-25", "blend-50", "tactician-v1",
           "planner-v1", "planner-v3", "r3"]

# All distinct cyclic arrangements, including adjacent and alternating seats.
PATTERNS = {2: ["ab"], 3: ["aab", "abb"],
            4: ["aaab", "abbb", "aabb", "abab"],
            5: ["aaaab", "abbbb", "aaabb", "aabab", "aabbb", "ababb"]}
SCALE = 400. / math.log(10.)


def series(pairs, games, seed, workers):
    """Allocate one contiguous range of independent deal seeds, without reuse."""
    for n, a, b in pairs:
        layouts = PATTERNS[n]
        assert games % (n * len(layouts)) == 0
        for layout in layouts:
            jobs = [a if seat == "a" else b for seat in layout]
            yield dict(policies=jobs, games=games // len(layouts), seed=seed, workers=workers)
            seed += games // (n * len(layouts))


def run(exe, jobs, outfile):
    outfile.parent.mkdir(exist_ok=True, parents=True)
    total = 0
    t0 = time.monotonic()
    count = len(jobs)
    with results.league(exe, outfile) as (out, play):
        for i, job in enumerate(jobs):
            row = play(job)
            names = job["policies"]
            a = names[0]
            b = next(s for s in names if s != a)
            mask = np.array([v == a for v in names])
            blocks = np.array(row["blocks"])
            assert len(blocks) * len(names) == job["games"]
            assert np.allclose(blocks.sum(axis=1), 1.)
            shares = blocks[:,mask].sum(1).round(12).tolist()
            record = dict(a=a, b=b, layout="".join("a" if v == a else "b" for v in names),
                          seed=job["seed"], shares=shares)
            print(json.dumps(record, separators=(",", ":")), file=out)
            total += job["games"]
            if i % 24 == 0 or i+1 == count:
                print(f"{i+1}/{count}, {total} matches in {time.monotonic()-t0:.1f}s, {a} vs {b} ({len(names)}p)",
                      flush=True)


def read(files):
    rows = defaultdict(list)
    used = []
    for path in files:
        with gzip.open(path, "rt") as src:
            for line in src:
                row = json.loads(line)
                row["shares"] = np.array(row["shares"])
                used.append((row["seed"], row["seed"] + len(row["shares"])))
                rows[len(row["layout"])].append(row)
    used.sort()
    if any(a[1] > b[0] for a, b in zip(used, used[1:])):
        raise ValueError("deal seed overlap")
    return rows


def logistic(x):
    return 1. / (1. + np.exp(-x.clip(-35.,35.)))


def fit(rows, names):
    """Score equations with a fixed easy reference and cluster-robust covariance."""
    index = {name:i for i,name in enumerate(names)}
    k = len(names)
    x = np.zeros((len(rows),k))
    offsets, sets = [], []
    for i,r in enumerate(rows):
        x[i,index[r["a"]]] = 1
        x[i,index[r["b"]]] = -1
        offsets.append(math.log(r["layout"].count("a")/r["layout"].count("b")))
        sets.append(r["shares"])
    x = x[:,1:]
    n = np.array([len(s) for s in sets])
    y = np.array([s.sum() for s in sets])
    offset = np.array(offsets)
    values = np.zeros(k-1)
    for _ in range(80):
        p = logistic(x @ values + offset)
        h = x.T @ (x*(n*p*(1.-p))[:,None])
        step = np.linalg.solve(h,x.T @ (y-n*p))
        values += step
        if np.max(np.abs(step)) < 1.e-10:
            break
    else:
        raise ArithmeticError("No finite connected rating solution")
    # Each entire same-deal rotation is the independent sample. Conditioning on
    # layout avoids counting differences between layouts as resampling noise.
    var = np.array([len(s)*np.var(s,ddof=1) for s in sets])
    influence = np.linalg.solve(h, x.T)
    cov = (influence * var) @ influence.T
    return np.r_[0.,values]*SCALE, np.pad(cov,((1,0),(1,0)))*SCALE**2


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--exe",default="target/release/examples/r4_arena")
    p.add_argument("--workers",type=int,default=WORKERS)
    p.add_argument("--games",type=int,default=2400)
    p.add_argument("--seed",type=int,default=2000000000)
    p.add_argument("--out",type=Path,required=True)
    p.add_argument("--challenger")
    args = p.parse_args()
    if args.challenger:
        pairs = [(n, args.challenger, b) for b in ANCHORS for n in range(2,6)]
    else:
        pairs = [(n, a, b) for a,b in itertools.combinations(ANCHORS,2) for n in range(2,6)]
    run(args.exe,list(series(pairs,args.games,args.seed,args.workers)),args.out)
    if not args.challenger:
        for n,rows in read([args.out]).items():
            v,c = fit(rows,ANCHORS)
            print(n,dict(zip(ANCHORS,np.round(v).astype(int).tolist())))


if __name__=="__main__":
    main()
