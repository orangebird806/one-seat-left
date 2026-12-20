"""Cost of doubting a missed dragon in a four-player finish.

The listener varies one update, keeping previous observations, the deal and
the continuation fixed. Real misses are counted once, eligible forced feints
are weighted by their assumed frequency. The two groups are NOT random
samples from a single bluffing strategy. This is a sensitivity analysis.
"""
import argparse
from collections import defaultdict
import gzip
import json
from pathlib import Path

import numpy as np

PRIOR = (0., .02, .06, .12, .25, .5, 1.)
RATES = (0., .01, .025, .05, .1, .25, .5, 1.)


def read(path):
    with (gzip.open if path.suffix == ".gz" else open)(path, "rt", encoding="utf-8") as f:
        return [json.loads(line) for line in f]


def analyze(rows, games):
    seen, ids = set(), set()
    conditional = rows[0].get("conditional", [])
    settings = PRIOR + tuple(f"context-{v:g}" for v in conditional)
    for r in rows:
        key = (r["seed"], r["seq"])
        assert key not in seen and tuple(r["prior"]) == PRIOR
        assert type(r["feint"]) is bool
        assert r.get("conditional", []) == conditional
        seen.add(key)
        ids.add(key[0])
    assert 1 < len(ids) <= games
    y = np.asarray([r["outcomes"] for r in rows], dtype=float)
    assert y.shape == (len(rows), len(settings), 4)
    assert np.all((y[:, :, [0, 3]] >= 0) & (y[:, :, [0, 3]] <= 1))
    assert np.all((y[:, :, 1] >= 1) & (y[:, :, 1] <= 8))
    assert np.all((y[:, :, 2] >= 0) & (y[:, :, 2] <= 3))
    fake = np.array([r["feint"] for r in rows])
    out = {"deals": games, "deals_with_cases": len(ids), "prior": settings}
    for key, mask in (("honest", ~fake), ("forced", fake)):
        sub = y[mask]
        assert len(sub)
        out[key] = {"cases": len(sub), "casts": (sub[:, :, 1] == 1).sum(0).tolist(),
                    "damage": sub[:, :, 2].sum(0).tolist(),
                    "sum_equity": sub[:, :, 3].sum(0).tolist(),
                    "one_hp_cases": int(sum(r["hp"] == 1 for r in np.asarray(rows)[mask]))}

    # Each entry is a counterfactual, even when several occur on the same
    # deal. Group by the original seed to estimate uncertainty of their sum.
    grouped = defaultdict(lambda: np.zeros((2, len(settings))))
    for r, record in zip(rows, y):
        grouped[r["seed"]][int(r["feint"])] += record[:, 3] - record[0, 3]
    delta = np.asarray(list(grouped.values()))
    rates = []
    for a in RATES:
        gain = delta[:, 0] + a*delta[:, 1]
        mean = gain.sum(0)/games
        var = ((gain**2).sum(0) - games*mean**2)/(games-1)
        rates.append({"forced_fraction": a,
                      "per_1000_gain_over_trust": (1000*mean).tolist(),
                      "per_1000_se": (1000*np.sqrt(var.clip(min=0)/games)).tolist(),
                      "per_1000_regret": (1000*(mean.max()-mean)).tolist()})
    # Regret vs the best fixed setting is convex in the mixture fraction.
    # Its maximum on [0,1] occurs at an endpoint. This is a grid comparison,
    # not a guarantee against a caller who can choose which hands to bluff.
    regret = np.maximum(rates[0]["per_1000_regret"], rates[-1]["per_1000_regret"])
    out.update(rates=rates, max_fixed_mix_regret_per_1000=regret.tolist(),
               least_regret_prior=settings[int(np.argmin(regret))])
    return out


def with_selection(rows, games, selected):
    report = analyze(rows, games)
    if selected:
        import intervention
        examples = [r for path in selected for r in intervention.read(path)[0]]
        keys = {(r["seed"], r["seq"]) for r in examples}
        subset = [r for r in rows if not r["feint"] or (r["seed"], r["seq"]) in keys]
        assert len(keys) == len(examples) == sum(r["feint"] for r in subset)
        if keys:
            report["selective"] = analyze(subset, games)
    return report


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("records", nargs="+", type=Path)
    parser.add_argument("--games", required=True, type=int)
    parser.add_argument("--selected", type=Path, nargs="+",
                        help="intervention logs from the same deals to restrict the feints")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    result = with_selection([r for f in args.records for r in read(f)], args.games, args.selected)
    report = json.dumps(result, indent=2, allow_nan=False) + "\n"
    if args.out:
        args.out.write_text(report, encoding="utf-8")
    else:
        print(report, end="")


if __name__ == "__main__":
    main()
