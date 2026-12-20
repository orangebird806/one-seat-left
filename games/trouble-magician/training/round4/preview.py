"""Measure the frozen preview and optionally regenerate its compact training replays."""
import argparse
import gzip
import json
from pathlib import Path
import subprocess

import numpy as np
from matchups import MODELS, OUT, environment
import results
from validate import estimate, verify_or_save
from workload import WORKERS


SPLITS = {"check": (2260000000, 2400), "train": (2260100000, 24000), "dev": (2260200000, 2400)}
PREVIEW = "expectimax-v4"
FILE = OUT / "preview.jsonl.gz"


def cases():
    for n in (4, 2, 3, 5):
        # Independent of the initial selection, the new training corpus
        # and the final expert's tests. Do not recycle them for model fitting.
        games = 48000 if n == 4 else 18000
        size = 4800 if n == 4 else 3000
        for i in range(games // size):
            yield n, dict(policies=[PREVIEW]+["r3"]*(n-1), games=size,
                          seed=2250000000+100000*n+i*(size//n))


def measure(exe, workers):
    with results.league(exe, FILE, environment(MODELS/"signals.bin")) as (out, play):
        for n, spec in cases():
            row = play(dict(spec, workers=workers, **({"paired_calls": True} if n==4 else {})))
            print(json.dumps(row, separators=(",", ":")), file=out)
            print(n, spec["seed"], row["seconds"], row["shares"][0], flush=True)


def report():
    groups = {n: [] for n in range(2, 6)}
    with gzip.open(FILE, "rt") as f:
        for (n, spec), line in zip(cases(), f, strict=True):
            row = json.loads(line)
            assert all(row["job"][k] == v for k, v in spec.items())
            groups[n].append(row)
    rng = np.random.default_rng(5023047)
    data = {n: estimate(rows, rng, len(groups)) for n, rows in groups.items()}
    for n, item in data.items():
        print(n, item["games"], item["share"], item["simultaneous95"])
    verify_or_save(OUT/"preview.json", data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=["measure", "report", *SPLITS])
    parser.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"))
    parser.add_argument("--workers", type=int, default=WORKERS)
    parser.add_argument("--data", type=Path)
    args = parser.parse_args()
    if args.task in SPLITS:
        if args.data is None:
            parser.error("supply a new working directory via --data")
        args.data.mkdir(exist_ok=True, parents=True)
        seed, size = SPLITS[args.task]
        cmd = [args.exe_dir/"record_search", args.data/("now-"+args.task),
               str(seed), str(size), str(args.workers), "preview"]
        subprocess.run(cmd, check=True, env=environment(MODELS/"signals.bin"))
    else:
        if args.task == "measure":
            measure(args.exe_dir/"r4_arena", args.workers)
        report()


if __name__ == "__main__":
    main()
