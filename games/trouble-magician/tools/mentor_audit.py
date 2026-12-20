"""Summarise the independent teaching diagnostics without saving any hands.

See docs/MENTOR-DEVELOPMENT.md for the data generators. This never reads
rooms, does not estimate Elo, and does not change any policy.
"""
import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re
from statistics import fmean, stdev


def records(path):
    with path.open(encoding="utf-8") as f:
        return [json.loads(line) for line in f if line.strip()]


def summary(x):
    return dict(mean=fmean(x), paired_se=stdev(x) / math.sqrt(len(x)))


def study(rows):
    """One independent deal per matched set of arms, including both rosters."""
    def metric(name, i):
        return [r[name][i] for r in rows]

    def mean_result(samples):
        reached = sum(x[5] for x in samples)
        return dict(equity=fmean(x[0] for x in samples), round_win=fmean(x[1] for x in samples),
                    out=fmean(x[2] for x in samples), points=fmean(x[3] for x in samples),
                    next_acted=int(reached), next_miss=sum(x[4] for x in samples) / reached if reached else None)

    def effect(name, contrast, second=None):
        # Subtract within each deal before measuring uncertainty. In the
        # roster contrast all four arms share one starting deck.
        def arm(row, j):
            return sum(w * sample[j] for w, sample in zip(contrast, row[name]))
        def difference(row, j):
            other = sum(w * sample[j] for w, sample in zip(contrast, row[second])) if second else 0
            return arm(row, j) - other
        return {key: summary([difference(row, j) for row in rows])
                for j, key in enumerate(("equity", "round_win", "out", "points"))}

    def forecast(contrast):
        return summary([sum(w*x for w, x in zip(contrast, row["forecast"])) for row in rows])

    return {
        "deals": len(rows),
        "alternatives": dict(sorted(Counter(str(r["alternative"]) for r in rows).items())),
        "forecast": {
            "mean_equity": [fmean(metric("forecast", i)) for i in range(4)],
            "dream_minus_alternative": forecast([1, -1, 0, 0]),
            "relative_signal_premium": forecast([1, -1, -1, 1]),
        },
        "blood": {
            "means": [mean_result(metric("blood", i)) for i in range(4)],
            "dream_minus_alternative": effect("blood", [1, -1]),
            "dream_minus_omission": effect("blood", [1, 0, -1]),
            "relative_signal_premium": effect("blood", [1, -1, -1, 1]),
        },
        "guests_minus_blood_dream_advantage": effect("guests", [1, -1], second="blood"),
        "guests": {
            "means": [mean_result(metric("guests", i)) for i in range(2)],
            "dream_minus_alternative": effect("guests", [1, -1]),
        },
    }


def openings(rows, start):
    for j, row in enumerate(rows):
        assert row["examined"] >= row["pairs"] >= row["dreams"] >= j+1
        assert row["alternative"] in (1, 2, 4, 5, 6, 7, 8)
        assert not j or row["examined"] > rows[j-1]["examined"]
        x, y, u, v = row["forecast"]
        assert 0 <= y <= x <= 1 and 0 <= u <= v <= 1
        assert len(row["blood"]) == 4 and len(row["guests"]) == 2
        for value, won, out, points, miss, seen in row["blood"] + row["guests"]:
            assert 0 <= value <= 1 and 0 <= points <= 7
            assert {won, out, miss, seen} <= {0, 1} and won+out <= 1 and miss <= seen
    return {
        "first_seed": start,
        "examined": rows[-1]["examined"], "visible_two": rows[-1]["pairs"],
        "recommended_dream": rows[-1]["dreams"],
        "order": ["dream", "alternative", "dream_omit", "alternative_omit"],
        "unit": "One synthetic deal. First round only. Equity prices the resulting scores with a common table.",
        "all": study(rows),
        "two_holders": study([r for r in rows if r["split"]]),
        "one_holder": study([r for r in rows if not r["split"]]),
    }


def matched(values):
    """Compare the two treatment arms with the initial deal as the unit."""
    x, y = zip(*values)
    return dict(means=[fmean(x), fmean(y)],
                second_minus_first=summary([b-a for a, b in values]))


def listener_results(rows):
    # One record per initial miscast. Keep the three seats separate, so
    # different listeners to the same utterance never count as independent.
    def shifts(group):
        values = dict(n=len(group))
        for key in ("expected", "raw"):
            values[key] = matched([r[key] for r in group])
        values["raw_increased"] = fmean(r["raw"][1] > r["raw"][0] + 1e-6 for r in group)
        if "decision" in group[0]:
            for metric in ("p", "dream", "miss"):
                pair = [[d[metric] for d in r["decision"]] for r in group]
                values[metric] = matched(pair)
                if metric == "p":
                    values["decision_increased"] = fmean(b > a + 1e-6 for a, b in pair)
        return values

    missed = [r for r in rows if r["heard"] is not None]
    result = dict(
        n=len(missed), order=["without", "with"],
        description="Conditional on a dream miss. Raw probabilities just after it. Only next seat decides.",
    )
    for row in missed:
        assert len(row["heard"]) == 3
        assert sum(d["holds"] for d in row["heard"]) == 1 + int(row["split"])
        next_seat = row["heard"][0]
        assert row["blood"][0]["opening"][5] == 1
        assert next_seat["decision"][1]["miss"] == row["blood"][0]["opening"][4]
        for d in row["heard"]:
            assert 0 <= d["expected"][1] <= d["expected"][0] <= 1
            assert all(-1e-8 <= z <= 1.000001 for z in d["raw"])
    for j, label in enumerate(("next", "opposite", "previous")):
        seat = [r["heard"][j] for r in missed]
        result[label] = {
            key: shifts(group)
            for key, group in (("all", seat), ("holds", [d for d in seat if d["holds"]]),
                               ("does_not_hold", [d for d in seat if not d["holds"]]))
            if len(group) >= 2
        }
    return result


def whole_matches(rows, seed):
    for i, row in enumerate(rows):
        assert row["examined"] >= row["pairs"] >= row["dreams"] >= i+1
        assert not i or rows[i-1]["examined"] < row["examined"]
        assert row["alternative"] in (1, 2, 4, 5, 6, 7, 8)
        x, y, u, v = row["forecast"]
        assert 0 <= y <= x <= 1 and 0 <= u <= v <= 1
        for key in ("blood", "guests"):
            assert len(row[key]) == 2
            for arm in row[key]:
                assert arm["rounds"] >= 2
                assert arm["share"] in (0, .25, 1/3, .5, 1)

    def compare(key, get):
        return matched([[get(arm) for arm in r[key]] for r in rows])

    def outcome(key):
        return dict(
            match_share=compare(key, lambda a: a["share"]),
            round_win=compare(key, lambda a: a["opening"][1]),
            first_round_points=compare(key, lambda a: a["opening"][3]),
            first_round_equity=compare(key, lambda a: a["opening"][0]),
            average_rounds=fmean(a["rounds"] for r in rows for a in r[key]),
        )

    def gain(r, k):
        return r[k][1]["share"] - r[k][0]["share"]

    # One holder with both visible stones or two holders with one each?
    # This split is visible to the caster before their first action. As
    # in the first-round study, these are exploratory subsets of the same
    # sample. Never divide by whether the caster hit or the listener won.
    by_holders = {}
    for label, split in (("two_holders", True), ("one_holder", False)):
        group = [r for r in rows if r["split"] == split]
        if len(group) < 2:
            continue
        by_holders[label] = dict(
            deals=len(group),
            alternatives=dict(sorted(Counter(str(r["alternative"]) for r in group).items())),
            **{k: matched([[a["share"] for a in r[k]] for r in group])
               for k in ("blood", "guests")},
        )
    if len(by_holders) == 2:
        for key in ("blood", "guests"):
            combined = sum(g["deals"]*g[key]["second_minus_first"]["mean"] for g in by_holders.values())
            assert abs(combined-sum(gain(r, key) for r in rows)) < 1e-7

    return dict(
        first_seed=seed, deals=len(rows), examined=rows[-1]["examined"],
        visible_two=rows[-1]["pairs"], recommended_dream=rows[-1]["dreams"],
        order=["dream", "alternative"], unit="One synthetic deal per four matches. Tied wins split equally.",
        forecast=matched([r["forecast"][:2] for r in rows]),
        blood=outcome("blood"), guests=outcome("guests"), by_holders=by_holders,
        improvement_blood_minus_guests=summary([gain(r, "blood")-gain(r, "guests") for r in rows]),
        separate_fork=listener_results(rows),
    )


def forecast_report(path):
    text = path.read_text(encoding="utf-8")
    header = re.search(r"matches per setting (\d+); offset (\d+)", text)
    assert header and "test result: ok" in text
    result = dict(matches=int(header[1]), offset=int(header[2]), order=["physical", "raw", "prior", "current"],
                  blood={}, mixed={})
    for line in text.splitlines():
        if not line.startswith(("blood ", "mixed ")):
            continue
        layout, group, n, truth, pred, loss, d, se = re.fullmatch(
            r"(\w+) (\w+) (\d+) (\S+) (\[.*?\]) (\[.*?\]) (\S+) (\S+)", line).groups()
        p, brier = json.loads(pred), json.loads(loss)
        assert len(p) == len(brier) == 4 and abs(brier[3] - brier[2] - float(d)) < 2e-6
        result[layout][group] = dict(n=int(n), occurred=float(truth), mean=p, brier=brier,
                                    current_minus_prior=float(d), match_cluster_se=float(se))
    assert all("all" in result[k] for k in ("blood", "mixed"))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--listeners", type=Path, required=True)
    parser.add_argument("--pairs", type=Path, required=True)
    parser.add_argument("--survey", type=Path, required=True)
    parser.add_argument("--openings", type=Path, required=True)
    parser.add_argument("--first-seed", type=int, default=6000000)
    parser.add_argument("--matches", type=Path)
    parser.add_argument("--match-seed", type=int, default=7500000)
    parser.add_argument("--repeats", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    paired = records(args.pairs)[-1]
    paired.pop("seconds", None)
    listeners = records(args.listeners)
    assert len(listeners) == len(paired["rows"]) == 5
    survey = json.loads(args.survey.read_text(encoding="utf-8").rsplit(": ", 1)[-1])
    assert len(survey) == 2 and all(len(group) == 6 for group in survey)
    results = dict(
        fixed_opening=dict(
            listeners=listeners,
            units="Listener guess/calls/miss are percentages. Other probabilities are fractions.",
            paired=paired,
        ),
        survey=dict(columns=["visible_two", "dream", "conceal", "muted_flip", "miss_mark_flip", "one_cast_flip"],
                    two_holders=survey[0], one_holder=survey[1]),
        new_openings=openings(records(args.openings), args.first_seed),
        repeat_forecast=forecast_report(args.repeats),
    )
    if args.matches:
        assert args.match_seed >= args.first_seed + results["new_openings"]["examined"]
        results["complete_matches"] = whole_matches(records(args.matches), args.match_seed)
    args.out.write_text(json.dumps(results, indent=2, allow_nan=False)+"\n", encoding="utf-8")


if __name__ == "__main__":
    main()
