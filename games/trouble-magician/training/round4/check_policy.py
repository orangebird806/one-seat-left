"""Cross-check the shipped expert against the offline candidate.

The optional replay check starts new matches with the research caller's
selective feint disabled from the beginning. This is independent of the
in-arena control that clones a match at its first feint and replaces the
call using the embedded agent's recorded alternative.
"""
import argparse
import gzip
import json
from pathlib import Path
import subprocess

import numpy as np

from audit_bluff import policies
from game_effect import shares, track
from general import FOCUSED
from matchups import ALL_POLICIES, MODELS, TABLES, environment
from validate import EXPERT, ROOT
from workload import WORKERS


def play(args, lineup, seed, games):
    env = environment(MODELS/"signals.bin")
    if len(lineup) != 4:
        env["TM_OBSERVER3"] = str(MODELS/"readerG2.bin")
        env["TM_MULTI"] = str(MODELS/"multi2.bin")
    spec = dict(policies=lineup, seed=seed, games=games, workers=min(args.workers, games//len(lineup)))
    raw = subprocess.check_output([args.exe], input=json.dumps(spec)+"\n", text=True, env=env)
    row = json.loads(raw)
    assert row["job"] == spec
    for item in row["stats"]:
        del item["nanos"], item["obs_nanos"]
    return row["stats"], row["blocks"]


def compare(args):
    for n in range(2, 6):
        candidate = ALL_POLICIES[args.variant] if n == 4 else FOCUSED
        fields = list(TABLES.values()) if n == 4 else [["r3"]*(n-1), [candidate]*(n-1)]
        for i, opponents in enumerate(fields):
            seed = 1920000000 + 100000*n + 1000*i
            a = play(args, [candidate, *opponents], seed, n*args.deals)
            b = play(args, [EXPERT, *opponents], seed, n*args.deals)
            assert a == b, (n, opponents)
        print(n, "players,", n*args.deals*len(fields), "paired matches agree.", flush=True)


def replay(args):
    ordinary, _, _ = policies(args.variant)
    checked = 0
    # These stages use the same research weights, or no research opponents.
    # Other stages pin different generations to the same environment keys.
    for stage in ("signals", "primary", "ladder", "mixed"):
        n = 0
        with gzip.open(ROOT/(stage+".jsonl.gz"), "rt") as f:
            for record in map(json.loads, f):
                job = record["job"]
                if not track(job):
                    continue
                cases = record["paired_calls"]
                for seed in sorted({c["seed"] for c in cases})[:4]:
                    expected = np.array(record["blocks"][seed-job["seed"]])
                    enabled = play(args, job["policies"], seed, 4)[1][0]
                    np.testing.assert_allclose(enabled, expected, atol=1e-12, rtol=0)
                    for case in cases:
                        if case["seed"] == seed:
                            expected += (shares(case["disabled"])-shares(case["enabled"]))/48
                    control = play(args, [ordinary]+job["policies"][1:], seed, 4)[1][0]
                    np.testing.assert_allclose(control, expected, atol=1e-12, rtol=0)
                    n += 1
        print(stage, n, "affected deals reproduced from the initial state.", flush=True)
        checked += n
    assert checked, "No feint was replayed"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--variant", choices=ALL_POLICIES)
    parser.add_argument("--exe", type=Path, default=Path("target/release/examples/r4_arena"))
    parser.add_argument("--workers", type=int, default=WORKERS)
    parser.add_argument("--deals", type=int, default=8)
    parser.add_argument("--replay", action="store_true")
    args = parser.parse_args()
    if not (1 <= args.deals <= 1000 and args.workers > 0):
        parser.error("use 1 to 1,000 deals and a positive worker count")
    if not args.variant:
        args.variant = json.loads((MODELS.parent/"promotion.json").read_text())["four_player_policy"]
    compare(args)
    if args.replay:
        replay(args)


if __name__ == "__main__":
    main()
