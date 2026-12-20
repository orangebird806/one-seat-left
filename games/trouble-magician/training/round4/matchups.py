"""Four-player selection against fixed tables, separate from final verification.

Compare each candidate on the same deals, rotating the seats and the order of
the three opponents. A column denotes one specified distribution of tables.
Both the maximum minimum share and the minimum worst shortfall are restricted
to this small game. Neither certifies performance against arbitrary players.
"""
import argparse
import gzip
import itertools
import json
import math
import os
from pathlib import Path
import results
import time

import numpy as np

from calibrate import ROOT
from workload import WORKERS

OUT = ROOT/"development"
MODELS = Path("models/round4/research")
ORIGINAL = "signal:feint:hold:adjust-100:field-68:reach:v2:guard-aware"
NORMAL = "owl:" + ORIGINAL + ":5:10:120:25"
LEARNED = NORMAL.replace(":v2:", ":candidate:v2:")
POLICIES = {
    "ordinary": NORMAL,
    "next": "conceal-195:" + NORMAL,
    "table": "veil-120:" + NORMAL,
    "learned": LEARNED,
    "both": "veil-120:" + LEARNED,
    "stakes": "stakesveil-120:" + LEARNED,
    "neighbor": "neighbor-195:" + LEARNED,
    "gentle": "veil-60:" + LEARNED,
    "strong": "veil-200:" + LEARNED,
    "coarse": "veil-120:" + ORIGINAL.replace(":v2:", ":candidate:v2:"),
}
# Follow-up after measuring over-concealment on the previous generation.
# Keep those comparisons separate and reuse their deals, never re-running
# the original rows. Combined estimates are development results.
RESTRAINED = "exposure-30:"+LEARNED
ADDITIONAL = {
    "selective": "likely-120:"+LEARNED,
    "cautious": "likely-120:"+RESTRAINED,
    "light": "likely-60:"+RESTRAINED,
    "firm": "likely-180:"+RESTRAINED,
}
# On fixed histories, reducing the style prior injected per observation
# improved both likelihood and Brier score in all five development sets.
# Isolate it from the concealment changes in two matched contrasts.
STABLE = {
    "steady": "likely-120:evidence-950-25-2:"+LEARNED,
    "steady_light": "likely-60:evidence-950-25-2:"+RESTRAINED,
}
# Keep the exposure prior fixed and compare two ways of using the reader
# probability while weighting the listener's chance to win the match.
THREATS = {
    "targeted": "likelystakes-120:"+LEARNED,
    "expected": "expectedstakes-120:"+LEARNED,
}
ALL_POLICIES = POLICIES | ADDITIONAL | STABLE | THREATS
TABLES = {
    "previous": ["r3"]*3,
    "mixed": ["r3", "planner-v3", ORIGINAL],
    "ordinary": [ORIGINAL]*3,
    "misleading": ["conceal-110:"+ORIGINAL, "veil-120:"+ORIGINAL, "veil-60:"+ORIGINAL],
    "bluffers": ["bait:"+ORIGINAL]*2 + ["vary-12:"+ORIGINAL],
    "aware": [POLICIES["coarse"]]*3,
}
GAMES = 4800


def environment(reader):
    env = {k: v for k, v in os.environ.items() if not k.startswith("TM_")}
    settings = dict(OBSERVER="reader14", REACH="static5", ADAPTIVE="wfield1",
                    PROFILES="fprofiles1", CALIBRATION="correct3")
    for key, stem in settings.items():
        env["TM_"+key] = str(MODELS/(stem+".bin"))
    env["TM_OBSERVER3"] = str(reader)
    env["TM_FEINTS"] = os.pathsep.join(map(str, sorted((MODELS/"shout4").glob("feint-*.bin"))))
    return env


def cohort(additional=False, stable=False, threats=False):
    if sum((additional, stable, threats)) > 1:
        raise ValueError("select one cohort at a time")
    if threats:
        return "stakes", THREATS
    if stable:
        return "steady", STABLE
    if additional:
        return "recognize", ADDITIONAL
    return "choice", POLICIES


def jobs(column, games=GAMES, additional=False, stable=False, threats=False):
    _, candidates = cohort(additional, stable, threats)
    orders = sorted(set(itertools.permutations(TABLES[column])))
    seed = 1840000000 + 100000*list(TABLES).index(column)
    assert games % (4*len(orders)) == 0 and games <= 400000
    for order in orders:
        for name, policy in candidates.items():
            yield name, dict(policies=[policy, *order], games=games//len(orders), seed=seed)
        seed += games//(4*len(orders))


def file(folder, column, additional=False, stable=False, threats=False):
    stem, _ = cohort(additional, stable, threats)
    return folder/f"{stem}-{column}.jsonl.gz"


def run(args):
    args.out.mkdir(exist_ok=True, parents=True)
    start = time.monotonic()
    env = environment(args.reader)
    group = dict(additional=args.additional, stable=args.stable, threats=args.threats)
    for column in args.tables:
        path = file(args.out, column, **group)
        with results.league(args.exe, path, env) as (f, play):
            for name, spec in jobs(column, args.games, **group):
                job = dict(spec, workers=args.workers)
                row = play(job)
                shares = np.asarray(row["blocks"])[:, 0]
                result = dict(candidate=name, **spec, shares=shares.round(12).tolist())
                print(json.dumps(result, separators=(",", ":")), file=f)
                print(f"{time.monotonic()-start:.2f} {column} {name} "
                      f"{job['games']} {shares.mean():.3%}", flush=True)


def maximin(scores):
    """Enumerate vertices of the small row-player linear program."""
    n, m = scores.shape
    best, mix = -math.inf, None
    for k in range(1, min(n, m)+1):
        for support in itertools.combinations(range(n), k):
            rows = scores[list(support)]
            for tight in itertools.combinations(range(m), k):
                # All tight columns have the same payoff. Probabilities sum to one.
                a = rows[:, list(tight)].T
                try:
                    p = np.linalg.solve(np.vstack([np.ones(k), a[1:]-a[0]]),
                                        np.eye(k)[0])
                except np.linalg.LinAlgError:
                    continue
                if p.min() < -1.e-8 or not np.isfinite(p).all():
                    continue
                p = p.clip(min=0.)
                p /= p.sum()
                guarantee = (p @ rows).min()
                if guarantee > best + 1.e-11:
                    best = guarantee
                    mix = np.zeros(n)
                    mix[list(support)] = p
    return float(best), mix


def solve(matrix, policies=POLICIES):
    value, mixture = maximin(matrix)
    loss, table = maximin(-matrix.T)
    if abs(value+loss) > 1.e-8:
        raise ValueError("the primal and dual bounds disagree")
    return dict(value=value, mixture=dict(zip(policies, mixture.tolist(), strict=True)),
                opponents=dict(zip(TABLES, table.tolist())))


def outcomes(folder, column, games, additional=False, stable=False, threats=False):
    group = dict(additional=additional, stable=stable, threats=threats)
    _, candidates = cohort(**group)
    paired = {name: [] for name in candidates}
    with gzip.open(file(folder, column, **group), "rt") as f:
        for line, (name, spec) in zip(f, jobs(column, games, **group), strict=True):
            row = json.loads(line)
            values = row.pop("shares")
            assert row == dict(candidate=name, **spec)
            assert len(values)*4 == spec["games"]
            assert all(0. <= v <= 1. and abs(v*48-round(v*48)) < 1e-8 for v in values)
            paired[name].extend(values)
    return np.array(list(paired.values()))


def select(means, errors, shortfalls):
    """Prefer a smaller worst loss to a tiny increase in the overall mean.

    The margin is a selection heuristic on development games. It is not a
    confidence statement after searching among all these alternatives.
    """
    leader = max(means, key=means.get)
    close = [k for k in means if means[leader]-means[k] <= errors[leader][k]+1e-12]
    chosen = min(close, key=lambda k: (shortfalls[k], -means[k], k))
    return dict(mean_leader=leader, within_one_paired_se=close, chosen=chosen)


def analyze(folder, games, additional=False):
    policies = ALL_POLICIES if additional else POLICIES
    scores, errors, changes, differences = [], {}, {}, []
    # Only this pair changes the turn search and keeps the reader, feint
    # and concealment decisions otherwise identical.
    fine, coarse = [list(policies).index(key) for key in ("both", "coarse")]
    for column, rivals in TABLES.items():
        observed = outcomes(folder, column, games)
        if additional:
            observed = np.vstack([observed, outcomes(folder, column, games, True),
                                  outcomes(folder, column, games, stable=True),
                                  outcomes(folder, column, games, threats=True)])
        scores.append(observed.mean(1))
        orders = len(set(itertools.permutations(rivals)))
        # Compute paired changes within the same deal, keeping order fixed.
        change = (observed-observed[:1]).reshape(len(policies), orders, -1)
        se = np.sqrt(change.var(2, ddof=1).mean(1)/observed.shape[1])
        errors[column] = dict(zip(policies, se.tolist()))
        # All pairwise contrasts on common deals for post-selection review.
        paired = change[:, None] - change[None, :]
        differences.append(paired.var(3, ddof=1).mean(2)/observed.shape[1])
        delta = change[fine]-change[coarse]
        changes[column] = dict(share_difference=float(delta.mean()),
                               se=float(np.sqrt(delta.var(1, ddof=1).mean()/delta.size)))
    matrix = np.asarray(scores).T
    regret = matrix.max(0) - matrix
    lower = solve(matrix, policies)
    relative = solve(-regret, policies)
    relative["shortfall"] = -relative.pop("value")
    # Simultaneously cover every cell, hence all mixtures chosen after
    # seeing them. The rows share deals, the inequality does not need
    # independence across rows. Treat a four-seat rotation as one trial.
    radius = math.sqrt(math.log(matrix.size/.05)/(2*games/4))
    lower["simultaneous_lower95"] = max(0., lower["value"]-radius)
    # Equal weight for each table distribution. The independent sources of
    # variance are the disjoint deals in each column, not the policies.
    mean_se = np.sqrt(np.sum(differences, axis=0))/len(TABLES)
    paired_se = {name: dict(zip(policies, row.tolist()))
                 for name, row in zip(policies, mean_se, strict=True)}
    result = dict(games=games*matrix.size, per_cell=games, policies=policies, tables=TABLES,
                  share={}, paired_se_vs_ordinary=errors, focused_vs_coarse=changes,
                  empirical_maximin=lower, mean_paired_se=paired_se,
                  empirical_minimax_regret=relative, worst_shortfall={}, mean={})
    for name, row, gaps in zip(policies, matrix, regret):
        result["share"][name] = dict(zip(TABLES, row.tolist()))
        result["worst_shortfall"][name] = float(gaps.max())
        result["mean"][name] = float(row.mean())
    # A single extremely strong or weak field should not decide both
    # comparisons. Report the best relative performance and absolute floor.
    result["minimum"] = {k: min(v.values()) for k,v in result["share"].items()}
    result["best_mean"] = max(policies, key=result["mean"].get)
    result["best_pure_floor"] = max(policies, key=result["minimum"].get)
    result["smallest_worst_shortfall"] = min(policies, key=result["worst_shortfall"].get)
    if additional:
        result["selection"] = select(result["mean"], paired_se, result["worst_shortfall"])
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("step", choices=["run", "report"])
    ap.add_argument("--reader", type=Path, default=MODELS/"signals.bin")
    ap.add_argument("--exe", type=Path, default=Path("target/release/examples/r4_arena"))
    ap.add_argument("--out", type=Path, default=OUT)
    ap.add_argument("--games", type=int, default=GAMES)
    ap.add_argument("--workers", type=int, default=WORKERS)
    ap.add_argument("--tables", nargs="+", choices=TABLES, default=list(TABLES))
    subset = ap.add_mutually_exclusive_group()
    subset.add_argument("--additional", action="store_true",
                        help="run audience variants, or include all follow-ups in the joint report")
    subset.add_argument("--stable", action="store_true", help="run only the reduced forgetting variants")
    subset.add_argument("--threats", action="store_true", help="run only the threat-sensitive variants")
    args = ap.parse_args()
    if args.step == "run":
        run(args)
    else:
        if args.stable or args.threats:
            ap.error("use report --additional for the combined results")
        result = analyze(args.out, args.games, args.additional)
        dest = args.out/("combined.json" if args.additional else "matchups.json")
        if not dest.exists():
            with dest.open("x") as f:
                print(json.dumps(result, indent=2, allow_nan=False), file=f)
        elif result != json.loads(dest.read_text()):
            raise ValueError("recorded selection matrix differs from the observations")
        for name, row in result["share"].items():
            print(name, np.round(100*np.array(list(row.values())), 2),
                  "max shortfall", round(100*result["worst_shortfall"][name], 2))
        print(result["empirical_maximin"])
        print(result["empirical_minimax_regret"])
        if args.additional:
            print(result["selection"])


if __name__ == "__main__":
    main()
