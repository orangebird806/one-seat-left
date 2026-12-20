"""Check every recorded rotation, check the three frozen levels, then refit from scratch."""
import argparse
import gzip
import itertools
import json
import math
from collections import defaultdict
from pathlib import Path

import numpy as np

from calibrate import ANCHORS, ROOT, batches
from ladder import LOCK, ELIGIBLE, EXPERT, STANDARD, files, report, locked_levels
from rating import series
from validate import STAGES, jobs, verify_or_save


def planned(stage):
    if stage == "reference":
        pairs = ((n, a, b) for a, b in itertools.combinations(ANCHORS, 2) for n in range(2, 6))
        spec = (pairs, 2400, 2000000000)
    elif stage == "expert-reference":
        pairs = ((n, EXPERT, b) for b in ANCHORS for n in range(2, 6))
        spec = (pairs, 2400, 2100000000)
    else:
        spec = batches(stage)
    return series(*spec, workers=1)


def audit(stages):
    records = defaultdict(list)
    ranges = []
    result = {}
    for stage in stages:
        path, = files([stage])
        planned_jobs = planned(stage)
        games = blocks = 0
        counts = defaultdict(int)
        with gzip.open(path, "rt") as f:
            for line, job in zip(f, planned_jobs, strict=True):
                row = json.loads(line)
                names = job["policies"]
                n = len(names)
                assert row["a"] != row["b"] and row["seed"] == job["seed"]
                assert [row[x] for x in row["layout"]] == names and set(row["layout"]) == set("ab")
                values = row["shares"]
                assert all(0. <= x <= 1. and math.isfinite(x) for x in values)
                assert n*len(values) == job["games"]
                # In one match every seat share is 0 or 1/k for some k <= n.
                denom = n*math.lcm(*range(1, n+1))
                assert all(abs(v*denom-round(v*denom)) < 1.e-7 for v in values)
                games += job["games"]
                counts[n] += job["games"]
                blocks += len(values)
                ranges.append((row["seed"], row["seed"]+len(values), stage))
                row["shares"] = np.array(values)
                records[n].append(row)
        print(f"{stage:18s} {games:>9,} matches  {blocks:>9,} deals", flush=True)
        result[stage] = {"games": games, "deals": blocks, "games_per_size": dict(counts)}
    for stage in STAGES:
        for job in jobs(stage):
            ranges.append((job["seed"], job["seed"]+job["games"]//len(job["policies"]), stage))
    ranges.sort()
    for before, after in zip(ranges, ranges[1:]):
        if before[1] > after[0]:
            raise ValueError(f"Seed reuse between {before} and {after}")
    return records, result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--stages", nargs="+", help="verify a subset of completed screening files")
    args = parser.parse_args()
    records, stats = audit(args.stages or ["reference", "expert-reference", *STANDARD])
    if not args.stages:
        recomputed = json.loads(json.dumps(report(records)))
        if locked_levels(recomputed) != json.loads(LOCK.read_text()):
            raise RuntimeError("The published lower levels changed")
        if recomputed != json.loads((ROOT / "ratings.json").read_text()):
            raise RuntimeError("Ratings cannot be reproduced")
        if any(set(d["versions"]) != set(ELIGIBLE) | set(ANCHORS) | {EXPERT} for d in recomputed.values()):
            raise RuntimeError("The screening population changed")
        summary = {"games": sum(s["games"] for s in stats.values()),
                   "deals": sum(s["deals"] for s in stats.values()),
                   "eligible": len(ELIGIBLE), "anchors": ANCHORS, "stages": stats}
        verify_or_save(ROOT / "calibration.json", summary)


if __name__ == "__main__":
    main()
