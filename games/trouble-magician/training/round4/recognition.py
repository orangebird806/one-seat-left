"""How well can a four-seat reader recognize its audience from past play?

Replays are a development diagnostic. No policy sees the style labels used
to group the predictions. Changing a prior replays the same public histories
and therefore need not have the same effect as changing the actual policy.
"""
import argparse
from collections import defaultdict
import gzip
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import numpy as np

from matchups import MODELS, OUT, environment
from sensitivity import MODE, POOLS, READS
from workload import WORKERS

SAMPLE = READS//2
OPTIONS = ("exposure-10:"+MODE[1], "exposure-30:"+MODE[1])


def run(args, folder):
    for name in POOLS:
        replay = args.data / (name+"-test.jsonl")
        for tag, operation in [("styles", ["recognize", replay, str(READS), MODE[1]]),
                               ("exposure", ["compare", replay, str(SAMPLE), str(args.workers), *OPTIONS])]:
            with (folder/f"{tag}-{name}.jsonl").open("xb") as out:
                subprocess.run([args.exe, *operation], env=environment(MODELS/"signals.bin"),
                               stdout=out, check=True)


def archive(folder, out):
    for name in POOLS:
        for tag in ("styles", "exposure"):
            path = folder/f"{tag}-{name}.jsonl"
            with path.open("rb") as source, gzip.GzipFile(out/(path.name+".gz"), "xb", mtime=0) as dest:
                shutil.copyfileobj(source, dest)


def groups(style):
    if style == 0:
        return "previous"
    if style in (1, 2, 3, 4, 12, 13, 14, 15):
        return "simple_or_planner"
    if style in (5, 7):
        return "early_readers"
    if style in (24, 25):
        return "concealing"
    assert style in (8, 9, 10) or 16 <= style <= 23
    return "turn_readers"


def summarize(folder):
    results = {}
    windows = defaultdict(lambda: defaultdict(lambda: np.zeros(7)))
    for name in POOLS:
        def load(tag):
            with gzip.open(folder/f"{tag}-{name}.jsonl.gz", "rt") as f:
                return list(map(json.loads, f))
        reference = load("postSig")
        variants = load("exposure")
        assert tuple(row["model"] for row in reference+variants) == MODE+OPTIONS
        assert all(row["games"] == READS for row in reference)
        assert all(row["games"] == SAMPLE for row in variants)
        rows = np.array([r["by_deal"][:SAMPLE] for r in reference+variants])
        assert rows.shape == (4, SAMPLE, 4)
        assert np.all(rows[:, :, 0] == rows[0, :, 0])
        n = rows[0, :, 0].sum()
        summary = {"decisions": int(n)}
        for values, label in zip(rows, ["reader14", "full", "10pct", "30pct"], strict=True):
            summary[label] = dict(zip(["nll", "brier", "hit"], (values[:, 1:].sum(0)/n).tolist()))
        results[name] = summary
        styles = load("styles")
        assert sum(item["sums"][0] for item in styles) == 3*reference[0]["summary"]["decisions"]
        for item in styles:
            stage = item["min_casts"]
            assert stage in (0, 1, 2, 4, 8, 16)
            windows[groups(item["style"])][stage] += item["sums"]
    categories = {}
    for family, stages in windows.items():
        categories[family] = {}
        for stage, values in sorted(stages.items()):
            n, p, w, old, planner, low, high = values
            if stage == 0:
                assert abs(p/n-.30) < 1e-10
            assert 0 < n and 0 <= low+high <= n
            categories[family][str(stage)] = dict(
                observations=int(n), reader=p/n, softened=w/n, previous=old/n,
                planner=planner/n, p_below_tenth=low/n, p_at_least_seven_tenths=high/n)
    return dict(matches=READS*len(POOLS), by_previous_casts=categories, exposure=results,
                exposure_matches=SAMPLE*len(POOLS))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--data", type=Path)
    source.add_argument("--collect", type=Path)
    parser.add_argument("--exe", type=Path, default=Path("target/release/examples/reader_eval"))
    parser.add_argument("--workers", type=int, default=WORKERS)
    parser.add_argument("--out", type=Path, default=OUT)
    args = parser.parse_args()
    if args.data:
        with tempfile.TemporaryDirectory() as tmp:
            run(args, Path(tmp))
            archive(Path(tmp), args.out)
    elif args.collect:
        archive(args.collect, args.out)
    summary = summarize(args.out)
    path = args.out/"recognition.json"
    if args.collect or args.data:
        with path.open("x") as f:
            print(json.dumps(summary, indent=2, allow_nan=False), file=f)
    elif summary != json.loads(path.read_text()):
        raise ValueError("recognition diagnostic differs")
    print("Verified audience probabilities and signal prior comparisons.")


if __name__ == "__main__":
    main()
