"""Does the additional search also help at the other player counts?

One challenger vs the default search has a known symmetric baseline, 1/n.
Against the previous expert compare the two versions on paired deals.
Use different deals for final verification.
"""
import argparse
import gzip
import json
import os
from pathlib import Path
import subprocess

import numpy as np

from matchups import MODELS, OUT
from workload import WORKERS

PLAIN = "multi:candidate:v2:mix"
FOCUSED = "owl:" + PLAIN + ":5:10:120:25"


def jobs():
    for n, games in [(2, 6000), (3, 4800), (5, 3600)]:
        seed = 1860000000 + 100000*n
        yield dict(policies=[FOCUSED] + [PLAIN]*(n-1), seed=seed, games=games)
        for policy in [PLAIN, FOCUSED]:
            yield dict(policies=[policy] + ["r3"]*(n-1), seed=seed+50000, games=1800)


def run(args, dest):
    env = {k:v for k,v in os.environ.items() if not k.startswith("TM_")}
    env["TM_MULTI"] = str(MODELS/"multi2.bin")
    env["TM_OBSERVER3"] = str(MODELS/"readerG2.bin")
    with subprocess.Popen([args.exe], env=env, text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as arena, gzip.open(dest, "xt") as f:
        for case in jobs():
            job = dict(case, workers=args.workers)
            print(json.dumps(job), file=arena.stdin, flush=True)
            row = json.loads(arena.stdout.readline())
            assert row["job"] == job
            scores = np.asarray(row["blocks"])[:,0]
            print(json.dumps(dict(case, shares=scores.round(12).tolist())), file=f)
            print(len(case["policies"]), case["games"], case["policies"][:2],
                  round(scores.mean(), 5), flush=True)
        arena.stdin.close()
        if arena.wait():
            raise RuntimeError("arena failed")


def summary(values):
    return dict(blocks=len(values), mean=values.mean(),
                se=values.std(ddof=1)/np.sqrt(len(values)))


def analyze(path):
    samples = {}
    with gzip.open(path, "rt") as f:
        for expected, row in zip(jobs(), map(json.loads, f), strict=True):
            shares = np.array(row.pop("shares"))
            n = len(row["policies"])
            assert row == expected and len(shares)*n == row["games"]
            assert np.all((shares >= 0.) & (shares <= 1.))
            samples.setdefault(n, []).append(shares)
    return {str(n): dict(against_default=summary(test), change_vs_equal=summary(test-1/n),
                         default_vs_r3=summary(old), focused_vs_r3=summary(new),
                         paired_change=summary(new-old))
            for n, (test, old, new) in samples.items()}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run", action="store_true")
    ap.add_argument("--exe", type=Path, default=Path("target/release/examples/r4_arena"))
    ap.add_argument("--out", type=Path, default=OUT)
    ap.add_argument("--workers", type=int, default=WORKERS)
    args = ap.parse_args()
    path = args.out / "general.jsonl.gz"
    if args.run:
        args.out.mkdir(exist_ok=True, parents=True)
        run(args, path)
    result = analyze(path)
    dest = args.out / "general.json"
    if args.run:
        with dest.open("x") as f:
            print(json.dumps(result, indent=2, allow_nan=False), file=f)
    elif result != json.loads(dest.read_text()):
        raise ValueError("different general search results")
    print("Verified general search comparisons.")


if __name__ == "__main__":
    main()
