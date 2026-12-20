"""Ablate concealment on paired, previously unseen four-player deals.

The focal expert still reads others and can feint. The only policy change
is to remove the price it puts on the information in its own move.
"""
import argparse
from collections import defaultdict
import gzip
import json
from pathlib import Path
import time

import numpy as np

from matchups import ALL_POLICIES, MODELS, environment
import results
from workload import WORKERS

# Fix the comparisons before the final deals. In these rosters the other
# agents either don't use research models, or use the same ones as the focal
# ablation. Some other validation groups load incompatible older networks.
GROUPS = {
    "primary": ["4"],
    "stress": ["former_and_planners", "unseen_preferences"],
    "mixed": ["all_levels"],
    "signals": ["hide_from_neighbors", "hide_from_table", "deceptive_mix"],
}
SEED = 590782
FILE = "hiding-control.jsonl.gz"


def unmasked(name):
    full = ALL_POLICIES[name]
    prefix, _, tail = full.partition(":")
    if prefix.split("-")[0] in ("likely", "conceal", "veil", "stakesveil", "neighbor",
                                "likelystakes", "expectedstakes"):
        return tail
    return full


def cases(protocol):
    assert protocol["hiding_groups"] == GROUPS
    for stage, labels in GROUPS.items():
        for case in protocol["tests"][stage]:
            if case["label"] in labels:
                assert len(case["policies"]) == 4
                assert case["policies"][0] in ("expert", "expectimax-v4")
                yield stage, case


def control(variant, stage, case):
    return {**case, "variant": variant, "stage": stage,
            "policies": [unmasked(variant), *case["policies"][1:]]}


def run(args, protocol):
    env = environment(MODELS/"signals.bin")
    start = time.monotonic()
    with results.league(args.exe, args.dir/FILE, env) as (stream, play):
        for stage, case in cases(protocol):
            meta = control(args.run, stage, case)
            job = {k: meta[k] for k in ["policies", "seed", "games"]}
            scores = np.array(play(dict(**job, workers=args.workers))["blocks"])[:, 0]
            # Exact twelfths per match, summed over a block of four rotations.
            units = np.rint(scores*48).astype(int)
            assert np.allclose(scores, units/48, atol=1e-12, rtol=0.)
            print(json.dumps(dict(**meta, units=units.tolist()), separators=(",", ":")), file=stream)
            print("%.1fs" % (time.monotonic()-start), stage, case["label"], len(units)*4,
                  "%.3f%%" % (scores.mean()*100), flush=True)


def compare(parts, rng, family, reps):
    """Use the original deal blocks and fixed opponent order proportions."""
    changes = np.zeros(reps)
    enabled = disabled = choices = changed = deals = 0
    for a, b, stats in parts:
        assert a.shape == b.shape and a.ndim == 1
        assert np.all((0 <= a) & (a <= 48)) and np.all((0 <= b) & (b <= 48))
        enabled += int(a.sum())
        disabled += int(b.sum())
        choices += int(stats["ordinary_choices"])
        changed += int(stats["concealed"])
        assert 0 <= stats["concealed"] <= stats["ordinary_choices"] <= stats["actions"]
        deals += len(a)
        values, counts = np.unique(a-b, return_counts=True)
        changes += rng.multinomial(len(a), counts/len(a), size=reps) @ values
    q = .025/family
    scale = 48*deals
    changes /= scale
    return dict(games=deals*4, deals=deals, choices=choices, changed=changed,
                changed_fraction=changed/choices, enabled=enabled/scale, disabled=disabled/scale,
                gain=(enabled-disabled)/scale, ci95=np.quantile(changes, [.025, .975]).tolist(),
                simultaneous95=np.quantile(changes, [q, 1.-q]).tolist())


def report(folder, protocol, variant):
    groups = defaultdict(list)
    originals = {}
    for stage, labels in GROUPS.items():
        with gzip.open(folder/(stage+".jsonl.gz"), "rt") as src:
            for r in map(json.loads, src):
                if r["label"] in labels:
                    assert r["job"]["seed"] not in originals
                    originals[r["job"]["seed"]] = r
    with gzip.open(folder/FILE, "rt") as f:
        for (stage, case), row in zip(cases(protocol), map(json.loads, f), strict=True):
            ctrl = np.array(row.pop("units"))
            assert row == control(variant, stage, case)
            orig = originals.pop(case["seed"])
            assert orig["label"] == case["label"]
            assert all(orig["job"][k] == case[k] for k in ("games", "policies", "seed"))
            assert orig["job"]["paired_calls"] and 4*len(ctrl) == case["games"]
            observed = np.array(orig["blocks"])[:, 0]
            units = np.rint(observed*48).astype(int)
            assert np.allclose(observed, units/48, atol=1e-12, rtol=0.)
            assert np.issubdtype(ctrl.dtype, np.integer)
            groups[stage+"/"+case["label"]].append((units, ctrl, orig["stats"][0]))
    assert not originals and len(groups) == sum(map(len, GROUPS.values()))
    rng = np.random.default_rng(SEED)
    reps = protocol["bootstrap_replicates"]
    comparisons = {k: compare(v, rng, len(groups), reps) for k, v in groups.items()}
    return dict(variant=variant, policy=ALL_POLICIES[variant], control=unmasked(variant),
                seed=SEED, replicates=reps, games=sum(g["games"] for g in comparisons.values()),
                groups=comparisons)


def main():
    from validate import ROOT, digest, verify_or_save
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run", choices=ALL_POLICIES)
    ap.add_argument("--exe", type=Path, default=Path("target/release/examples/r4_arena"))
    ap.add_argument("--dir", type=Path, default=ROOT)
    ap.add_argument("--workers", type=int, default=WORKERS)
    args = ap.parse_args()
    protocol = json.loads((args.dir/"protocol.json").read_text())
    if args.run:
        for name, expected in protocol["sha256"].items():
            if digest(Path(name)) != expected:
                raise ValueError("changed after registration: "+name)
        run(args, protocol)
    with gzip.open(args.dir/FILE, "rt") as f:
        variant = json.loads(f.readline())["variant"]
    data = report(args.dir, protocol, variant)
    verify_or_save(args.dir/"hiding.json", data)
    for table, effect in data["groups"].items():
        print(table, effect["games"], "%.2f%% changed" % (effect["changed_fraction"]*100),
              "%+.3f pp" % (effect["gain"]*100), np.round(np.array(effect["simultaneous95"])*100, 3))


if __name__ == "__main__":
    main()
