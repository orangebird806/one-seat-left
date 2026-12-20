"""Two diagnostics on development replays, independent of the rating pipeline.

Keep the information state fixed while varying pruning in turn search. Then
compare posterior predictions at the start of the same turns. This separates
the effect of estimating one's hand from that of optimizing conditional on it.
"""
import argparse
import gzip
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

import numpy as np

from corpus import SOURCES
from matchups import MODELS, OUT, environment
from workload import WORKERS

POOLS = ("q5", "q6", "pop", "q7", "signals")
PLAN = "hold:adjust-100:field-68:reach:candidate:v2:guard-aware"
MODE = ("hold:adjust-100:reach:v2:guard-aware", "hold:adjust-100:reach:candidate:v2:guard-aware")
SEARCH = ("fast", "default", "precise", "close", "reference")
FOCUSED = ("follow_only", "follow_25", "follow_16", "follow_10", "reference")
PLAYS = 216
READS = 960


def run(args, workspace):
    for name in POOLS:
        replay = args.data / (name+"-test.jsonl")
        env = environment(MODELS/"reader14.bin")
        for tag, flags in (("plan", []), ("follow", ["--focused"])):
            with (workspace/f"{tag}-{name}.jsonl").open("xb") as f:
                subprocess.run([args.exe_dir/"planning_check", replay, str(PLAYS), PLAN, *flags],
                               stdout=f, check=True, env=env)
        env = environment(MODELS/"signals.bin")
        with (workspace/f"postSig-{name}.jsonl").open("xb") as f:
            subprocess.run([args.exe_dir/"reader_eval", "compare", replay,
                            str(READS), str(args.workers), *MODE], stdout=f, check=True, env=env)


def archive(workspace, out):
    out.mkdir(exist_ok=True, parents=True)
    for tag in ("plan", "follow", "postSig"):
        for name in POOLS:
            path = workspace/f"{tag}-{name}.jsonl"
            with path.open("rb") as src, gzip.GzipFile(out/(path.name+".gz"), "xb", mtime=0) as dst:
                shutil.copyfileobj(src, dst)


def planning(out):
    rows = []
    for name in POOLS:
        with gzip.open(out/f"plan-{name}.jsonl.gz", "rt") as f:
            records = list(map(json.loads, f))
        first = SOURCES[name+"-test"].seed
        assert len(records) == PLAYS and [r[0] for r in records] == list(range(first, first+PLAYS))
        with gzip.open(out/f"follow-{name}.jsonl.gz", "rt") as f:
            for row, focused in zip(records, map(json.loads, f), strict=True):
                assert row[:3] == focused[:3] and row[3][-1] == focused[3][-1]
                row[3].extend(focused[3][:-1])
        rows.extend(records)
    n = sum(r[1] for r in rows)
    late = sum(r[2] for r in rows)
    result = dict(policy=PLAN, observer="reader14", matches=len(rows), decisions=n, late=late,
                  per_pool=PLAYS, settings={})
    for i, label in enumerate(SEARCH+FOCUSED[:-1]):
        group = [r[3][i] for r in rows]
        assert all(0 <= x["loss_over_one_point"] <= x["changed"] <= r[1]
                   for x, r in zip(group, rows, strict=True))
        result["settings"][label] = dict(
            changes=sum(x["changed"] for x in group),
            late_changes=sum(x["near_finish_changed"] for x in group),
            mean_leaves=sum(x["leaves"] for x in group)/n,
            mean_estimated_gap=sum(x["sum_loss"] for x in group)/n,
            maximum_estimated_gap=max(x["max_loss"] for x in group),
            gaps_over_one_point=sum(x["loss_over_one_point"] for x in group))
    assert not result["settings"]["reference"]["changes"]
    return result


def posterior(out, name):
    with gzip.open(out/f"postSig-{name}.jsonl.gz", "rt") as f:
        rows = list(map(json.loads, f))
    assert tuple(r["model"] for r in rows) == MODE
    scores = np.asarray([r["by_deal"] for r in rows])
    assert scores.shape == (2, READS, 4)
    counts = scores[0, :, 0]
    assert np.array_equal(counts, scores[1, :, 0])
    n = counts.sum()
    assert all(r["summary"]["decisions"] == n and r["summary"]["missing"] == 0 for r in rows)
    result = dict(matches=READS, decisions=int(n))
    for i, key in enumerate(["nll", "brier", "hit"], 1):
        before, after = scores[:, :, i]
        difference = (after.sum()-before.sum())/n
        # Delta method for a ratio of paired sums, clustered by whole match.
        residual = after-before-counts*difference
        se = residual.std(ddof=1)*np.sqrt(READS)/n
        assert np.allclose([r["summary"][key] for r in rows], [before.sum()/n, after.sum()/n])
        result[key] = dict(reader14=before.sum()/n, signals=after.sum()/n, change=difference, se=se)
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    source = ap.add_mutually_exclusive_group()
    source.add_argument("--data", type=Path, help="directory of replay logs for regenerating results")
    source.add_argument("--collect", type=Path, help="directory of precomputed diagnostics")
    ap.add_argument("--out", type=Path, default=OUT)
    ap.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"))
    ap.add_argument("--workers", type=int, default=WORKERS)
    args = ap.parse_args()
    if args.data:
        with tempfile.TemporaryDirectory() as tmp:
            run(args, Path(tmp))
            archive(Path(tmp), args.out)
    elif args.collect:
        archive(args.collect, args.out)
    results = dict(planning=planning(args.out), posterior={n: posterior(args.out, n) for n in POOLS})
    dest = args.out/"sensitivity.json"
    if args.collect or args.data:
        with dest.open("x") as f:
            print(json.dumps(results, allow_nan=False, indent=2), file=f)
    elif results != json.loads(dest.read_text()):
        raise ValueError("sensitivity diagnostics differ")
    print("Verified turn search and posterior diagnostics.")


if __name__ == "__main__":
    main()
