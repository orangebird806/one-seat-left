"""Evaluate the middle-difficulty candidates against the fixed reference pool."""
import argparse
from workload import WORKERS
from pathlib import Path

from rating import ANCHORS, run, series

ROOT = Path("reports/ai/round4")
REF = ROOT / "reference.jsonl.gz"
COUNTS = range(2, 6)
HISTORICAL = ["apprentice-v1", "planner-v2", "behavior-v1", "strategist-v1"]
SLOW = ["rollout-v1", "ismcts-v1", "belief-search-v1"]
OLD_NETS = ["nn:" + p.as_posix() for p in sorted(Path("models").glob("nn-round[123]/nn-*.json"))]
GRID = ([f"memory-{x}" for x in range(1,101)] +
        [f"blend-{x}" for x in range(1,100)])
GAPS = ([f"careful-{x}" for x in range(5,100,5)] +
        [f"planning-{x}" for x in range(5,100,5) if x != 50])
# Finish the whole public integer grid, including boundary values and ties.
DENSE = sorted({f"{family}-{x}" for family in ("memory", "blend", "careful", "planning")
                for x in range(101)} - set(GAPS + GRID))
# With the previous expert fixed at Hard, the closest integer blends in
# 3–5 player games lie near 4–6% and 11–12%. Screen each added weight at all sizes.
FINE = [f"blend-{i//10}.{i%10}" for i in (42, 44, 46, 48, 51, 52, 53, 54, 55, 56, 57, 58, 59, 105, 115, 125)]
SCREEN = ["blend-25", "tactician-v1", "planner-v3"]
# Broad neighborhoods from the 480-game-per-anchor development pilot.
# The final endpoints and the independent promotion deals are still unseen.
REGIONS = {
    2: {"memory": (10, 40), "blend": (24, 53)},
    3: {"memory": (40, 100), "careful": (0, 100), "blend": (35, 100), "planning": (0, 50)},
    4: {"careful": (0, 100), "blend": (40, 100), "planning": (0, 70)},
    5: {"careful": (0, 100), "blend": (50, 100), "planning": (0, 100)},
}


def pool_pairs(names, opponents):
    for a in names:
        if a not in ANCHORS:
            for n in COUNTS:
                for b in opponents:
                    yield n,a,b


def regional_pairs():
    for n, ranges in REGIONS.items():
        for prefix, (lo, hi) in ranges.items():
            for i in range(lo, hi + 1):
                name = f"{prefix}-{i}"
                if name not in ANCHORS:
                    for b in ANCHORS:
                        yield n, name, b


def batches(stage):
    if stage == "grid":
        return pool_pairs(HISTORICAL + GRID, ANCHORS), 240, 2010000000
    if stage == "gaps":
        return pool_pairs(GAPS, ANCHORS), 240, 2040000000
    if stage == "dense":
        return pool_pairs(DENSE, ANCHORS), 240, 2070000000
    if stage == "neural":
        return pool_pairs(OLD_NETS, SCREEN), 240, 2020000000
    if stage == "legacy-all":
        return pool_pairs(SLOW, ANCHORS), 240, 2050000000
    if stage == "legacy":
        return pool_pairs(SLOW, SCREEN), 240, 2030000000
    if stage == "regional":
        return regional_pairs(), 480, 2060000000
    if stage == "fine":
        return pool_pairs(FINE, ANCHORS), 240, 2090000000
    raise ValueError(stage)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("stage", choices=["grid", "legacy", "legacy-all", "neural", "gaps", "dense", "regional", "fine"])
    p.add_argument("--out", type=Path)
    p.add_argument("--exe", default="target/release/examples/r4_arena")
    p.add_argument("--workers", type=int, default=WORKERS)
    args = p.parse_args()
    pairs,games,seed = batches(args.stage)
    run(args.exe, list(series(pairs,games,seed,args.workers)),
        args.out or ROOT / f"{args.stage}.jsonl.gz")


if __name__ == "__main__":
    main()
