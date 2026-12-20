"""Compare the influence of individual actions and decay of opponent memory."""
import argparse
import gzip
import json
from pathlib import Path
import subprocess

import numpy as np

from matchups import MODELS, OUT, environment
from sensitivity import MODE, POOLS
from validate import verify_or_save
from workload import WORKERS

MATCHES = 320
SETTINGS = ("950-25-2", "1000-12-4", "1000-4-3", "900-50-20")
POLICIES = ["evidence-"+param+":"+MODE[1] for param in SETTINGS]


def score(folder, name):
    with gzip.open(folder/f"postSig-{name}.jsonl.gz", "rt") as f:
        baseline = list(map(json.loads, f))[1]
    with gzip.open(folder/f"retention-{name}.jsonl.gz", "rt") as f:
        rows = list(map(json.loads, f))
    assert baseline["model"] == MODE[1] and [r["model"] for r in rows] == POLICIES
    assert all(r["games"] == MATCHES and r["summary"]["missing"] == 0 for r in rows)
    data = np.asarray([r["by_deal"][:MATCHES] for r in [baseline, *rows]])
    assert data.shape == (1+len(SETTINGS), MATCHES, 4)
    counts = data[0, :, 0]
    assert np.all(data[:, :, 0] == counts)
    n = counts.sum()
    result = dict(decisions=int(n), matches=MATCHES, measurements={})
    for key, vals in zip(("950-25-12", *SETTINGS), data, strict=True):
        measurements = {}
        for k, metric in enumerate(("nll", "brier", "hit"), 1):
            delta = vals[:, k] - data[0, :, k]
            change = delta.sum()/n
            residual = delta-counts*change
            measurements[metric] = dict(mean=vals[:, k].sum()/n, change=change,
                                        se=residual.std(ddof=1)*np.sqrt(MATCHES)/n)
        result["measurements"][key] = measurements
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    source = ap.add_mutually_exclusive_group()
    source.add_argument("--data", type=Path)
    source.add_argument("--collect", type=Path)
    ap.add_argument("--out", type=Path, default=OUT)
    ap.add_argument("--exe", type=Path, default=Path("target/release/examples/reader_eval"))
    ap.add_argument("--workers", type=int, default=WORKERS)
    args = ap.parse_args()
    report = {}
    for name in POOLS:
        if args.data or args.collect:
            if args.collect:
                raw = (args.collect/(name+".evidence")).read_bytes()
            else:
                cmd = [args.exe, "compare", args.data/(name+"-test.jsonl"), str(MATCHES),
                       str(args.workers), *POLICIES]
                raw = subprocess.check_output(cmd, env=environment(MODELS/"signals.bin"))
            with gzip.GzipFile(args.out/f"retention-{name}.jsonl.gz", "xb", mtime=0) as dst:
                dst.write(raw)
        report[name] = score(args.out, name)
    verify_or_save(args.out/"retention.json", report)
    print("Verified style-memory comparisons at", sum(r["decisions"] for r in report.values()), "turns.")


if __name__ == "__main__":
    main()
