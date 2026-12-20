"""Independent, seat-rotated verification. Choose models before running these deals."""
import argparse
from workload import WORKERS
from collections import defaultdict
import gzip
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import results
import time

import numpy as np
import game_effect
import hiding_effect
import matchups

ROOT = Path("reports/ai/round4")
MODELS = Path("models/round4")
STAGES = ["primary", "ladder", "stress", "easy", "mixed", "contenders", "signals"]
STRESS = ("stress", "contenders", "signals")
EXPERT = "expectimax-v4"
LEVELS = ["easy", "normal", "hard", "expert"]
REPLICATES = 30000


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_or_save(path, data):
    """Never overwrite an archived result when rechecking its derivation."""
    text = json.dumps(data, indent=2, allow_nan=False)+"\n"
    if path.exists():
        if json.loads(path.read_text(encoding="utf-8")) != json.loads(text):
            raise ValueError(f"recomputed result differs from {path}")
    else:
        with path.open("x", encoding="utf-8") as f:
            f.write(text)


def lineups(ratings):
    return {n: dict(easy="apprentice-v2",
                    normal=info["closest"]["normal"][0]["version"],
                    hard="r3", expert=EXPERT)
            for n, info in ratings.items()}


def jobs(stage):
    """Disjoint deals between all conditions, except the n rotations within a block."""
    seed = 3000000000 + STAGES.index(stage) * 100000000

    def job(label, roster, games):
        nonlocal seed
        n = len(roster)
        assert games % n == 0
        spec = dict(label=label, policies=roster, games=games, seed=seed)
        seed += games // n
        return spec

    if stage == "primary":
        for n in range(2, 6):
            yield job(str(n), [EXPERT]+["r3"]*(n-1), 48000 if n == 4 else 18000)
    elif stage == "ladder":
        for n in range(2, 6):
            for weak, strong in itertools.combinations(LEVELS, 2):
                yield job(f"{n}/{strong}-vs-{weak}", [strong]+[weak]*(n-1), 7200)
    elif stage == "easy":
        for n in range(2, 6):
            yield job(str(n), ["easy"]+["apprentice-v1"]*(n-1), 9600)
    elif stage == "mixed":
        for order in itertools.permutations(LEVELS[:-1]):
            yield job("all_levels", ["expert", *order], 1600)
    elif stage == "signals":
        # The selection matrix used different stakes, concealment strengths
        # and opponents. Include new mixtures, including a skeptical reader
        # and a player who randomizes near ties. All use participant views.
        reader = "signal:feint:hold:adjust-100:field-68:reach:"
        alert = reader + "candidate:v2:guard-aware"
        standard = reader + "v2:guard-aware"
        mix = ["stakesveil-90:" + alert, "veil-175:" + standard,
               "vary-15:bait:" + reader + "candidate:v2:guard-broad"]
        groups = {
            "hide_from_neighbors": ["conceal-165:" + standard]*3,
            "hide_from_table": ["veil-155:" + alert]*3,
            "deceptive_mix": mix,
            # Same three strategies at the table. At the first score of
            # four, each opponent starts playing the next style in the cycle.
            "changing_styles": ["change:"+a+">"+b for a, b in zip(mix, mix[1:]+mix[:1])],
        }
        for group, lineup in groups.items():
            orders = sorted(set(itertools.permutations(lineup)))
            for order in orders:
                yield job(group, [EXPERT, *order], 12000 // len(orders))
    elif stage == "contenders":
        previous = "reach-old:v2:guard"
        reader = "adjust-100:field-68:reach:candidate:v2:"
        selective = "signal:feint:"+reader+"guard-light"
        rosters = {
            "recent_search": [previous]*3,
            "selective_feints": [selective]*3,
            "different_bluff_rates": [selective, "bait:"+reader+"guard",
                                      "vary-10:adjust-80:field-68:reach:v2:robust"],
        }
        for group, lineup in rosters.items():
            orders = sorted(set(itertools.permutations(lineup)))
            for order in orders:
                yield job(group, [EXPERT, *order], 19200 // len(orders))
    elif stage == "stress":
        # Opponent order is material in free-for-all play. Balance every
        # distinct ordering relative to our seat, and rotate the first player.
        baseline = "four-c:v2:mix"
        lineups = {
            "former_and_planners": ["r3", "planner-v3", "tactician-v1"],
            "unseen_preferences": ["risk-taker", "owl-hunter", "conservative"],
            "early_search": ["turn:mid"]*3,
            "specialists": [baseline]*3,
            "similar_strengths": [baseline, "wide:v2:strong", "wide:v2:tight"],
            "near_ties": ["vary-18:"+baseline]*3,
            "frequent_feints": ["bait:"+baseline]*3,
            "feints_and_skeptics": ["bait:"+baseline, "four-c:v2:guard", "vary-18:"+baseline],
            "adaptive_readers": ["aware:candidate:v2:guard"]*3,
            "dissimilar_strengths": ["r3", "aware:candidate:v2:guard", "four-c:v2:tight"],
            "feinting_readers": ["bait:aware:candidate:v2:mix"]*3,
        }
        for group, lineup in lineups.items():
            orders = sorted(set(itertools.permutations(lineup)))
            games = 4800 if group in ("former_and_planners", "unseen_preferences", "early_search") else 19200
            for order in orders:
                yield job(group, [EXPERT, *order], games // len(orders))
    else:
        raise ValueError(f"Unknown stage {stage}")


def opponent_settings():
    base = MODELS / "research"
    return {
        "stress": dict(OBSERVER="reader5", OBSERVER3="reader8", AWARE="aware2",
                       FOUR_C="four-c", WIDE="wide2"),
        "contenders": dict(OBSERVER="reader11", OBSERVER3="reader14", REACH_ALT="reach3",
                           REACH="static4", ADAPTIVE="wfield1", PROFILES="fprofiles1",
                           CALIBRATION="correct3",
                           FEINTS=[str(p.relative_to(base).with_suffix(""))
                                   for p in sorted((base / "shout2").glob("feint-*.bin"))]),
        "signals": dict(OBSERVER="reader14", OBSERVER3="signals", REACH="static5",
                        ADAPTIVE="wfield1", PROFILES="fprofiles1", CALIBRATION="correct3",
                        FEINTS=[str(p.relative_to(base).with_suffix(""))
                                for p in sorted((base / "shout4").glob("feint-*.bin"))]),
    }


def plan(out):
    ratings = json.loads((out / "ratings.json").read_text())
    sources = sorted(Path("crates/ai/src").rglob("*.rs")) + [
        Path("crates/engine/src/lib.rs"), Path("crates/ai/examples/r4_arena.rs"),
        Path("crates/ai/examples/round4/entrant.rs"), Path(__file__), out / "ratings.json"]
    files = [*sources, Path("crates/ai/examples/round4/mod.rs"),
             Path("crates/ai/examples/round4/paired_call.rs"), Path(game_effect.__file__), Path(results.__file__),
             Path(hiding_effect.__file__), Path(matchups.__file__),
             *sorted(MODELS.rglob("*.bin")), *sorted(Path("models").glob("nn-round[123]/nn-*.json")),
             Path("models/nn-round3/promotion.json"), MODELS/"levels.json"]
    for model in json.loads(Path("models/nn-round3/promotion.json").read_text())["expert_models"].values():
        paths = list(Path("models").glob("nn-round[23]/"+model+".json"))
        if len(paths) != 1:
            raise ValueError(f"Missing or ambiguous frozen model {model}")
        if paths[0] not in files:
            files.extend(paths)
    return {
        "lineups": lineups(ratings),
        "algorithm": "winner share, equal tie splits, full cyclic rotation, bootstrap of whole deal blocks",
        "primary_success": "simultaneous two-sided 95% lower limit > 1/n at every n",
        "secondary": "independent ordering and opponent diversity checks, all stress groups in one Bonferroni family",
        "paired_calls": "All four-player jobs with the expert first. Disable only its intentional dragon misses, "
                        "starting at the first one. Use every match equally and resample deal blocks within jobs.",
        "hiding_groups": hiding_effect.GROUPS,
        "hiding_comparison": "Repeat these four-seat jobs with only the focal expert's concealment penalty "
                             "removed. Pair by deal, stratify by job, correct jointly over these seven tables.",
        "opponent_models": opponent_settings(),
        "bounded_lower": "one-sided simultaneous 95% Hoeffding bound per family, assuming independent deal blocks",
        "bootstrap_seed": 721809,
        "bootstrap_replicates": REPLICATES,
        "sha256": {f.resolve().relative_to(Path.cwd()).as_posix(): digest(f) for f in files},
        "tests": {stage: list(jobs(stage)) for stage in STAGES},
    }


def stage_run(stage, cfg, exe, out, workers):
    env = {k: v for k, v in os.environ.items() if not k.startswith("TM_")}
    for key, stems in cfg["opponent_models"].get(stage, {}).items():
        if isinstance(stems, str):
            stems = [stems]
        assert stems
        env["TM_"+key] = os.pathsep.join(str(MODELS / "research" / (stem+".bin"))
                                         for stem in stems)
    start = time.monotonic()
    with results.league(exe, out/(stage+".jsonl.gz"), env) as (stream, play):
        for case in cfg["tests"][stage]:
            job = dict(case, workers=workers)
            if game_effect.track(case):
                job["paired_calls"] = True
            label = job.pop("label")
            row = play(job)
            row["label"] = label
            print(json.dumps(row, separators=(",", ":")), file=stream)
            print(f'{time.monotonic()-start:8.1f}s  {label:27s} {job["games"]:6d}  '
                  f'{row["shares"][0]:.3%}  {job["policies"]}', flush=True)


def estimate(parts, rng, family, reps=REPLICATES):
    """Resampling the empirical histogram is identical to sampling block indices.

    Within each opponent ordering a block has the same number of matches. Keep
    ordering weights fixed instead of resampling opponent identities or seats.
    """
    values = np.zeros(reps)
    total = blocks = 0
    n = len(parts[0]["shares"])
    games = sum(r["job"]["games"] for r in parts)
    for row in parts:
        arr = np.asarray(row["blocks"], dtype=float)
        assert arr.shape[0]*n == row["job"]["games"] and arr.shape[1] == n
        assert np.allclose(arr.sum(1), 1.) and np.allclose(arr.mean(0), row["shares"])
        assert np.all(arr >= 0.) and np.all(arr <= 1.0000001)
        v, counts = np.unique(arr[:, 0].round(12), return_counts=True)
        values += rng.multinomial(len(arr), counts/len(arr), size=reps) @ v
        total += arr[:, 0].sum()
        blocks += len(arr)
    values /= blocks
    q = .025/family
    ci = np.quantile(values, [.025, .975])
    simultaneous = np.quantile(values, [q, 1.-q])
    seconds = sum(r["seconds"] for r in parts)
    stats = defaultdict(float)
    by_policy = defaultdict(float)
    for r in parts:
        for name, share in zip(r["job"]["policies"], r["shares"], strict=True):
            by_policy[name] += share*r["job"]["games"]/games
        for k, v in r["stats"][0].items():
            stats[k] += v
    # A conservative cross-check independent of bootstrap accuracy, including
    # the case when no loss was observed. Its scope is the stated lineup.
    radius = math.sqrt(math.log(family/.05)/(2*blocks))
    return dict(games=games, deals=blocks, players=n, orders=len(parts),
                share=total/blocks, equal_share=1/n, ci95=ci.tolist(),
                hoeffding_lower95=max(0., total/blocks-radius),
                total_per_policy=dict(by_policy),
                simultaneous95=simultaneous.tolist(), family=family, seconds=seconds,
                casts=int(stats["casts"]), hit=stats["hits"]/stats["casts"],
                known_false_dragons=int(stats["intentional_dragons"]),
                ordinary_choices=int(stats["ordinary_choices"]), concealed=int(stats["concealed"]),
                critical_feints_received=int(stats["bluffed_before_win"]),
                answered_with_dragon=int(stats["answered_dragon"]),
                ms_per_action_including_observation=(
                    (stats["nanos"]+stats["obs_nanos"])/stats["actions"]/1e6))


def report(cfg, out):
    rng = np.random.default_rng(cfg["bootstrap_seed"])
    result = {}
    comparisons = []
    previous = 0
    stress_size = sum(len({j["label"] for j in cfg["tests"][stage]}) for stage in STRESS)
    for stage in STAGES:
        groups = defaultdict(list)
        with gzip.open(out / (stage + ".jsonl.gz"), "rt") as f:
            for case, line in zip(cfg["tests"][stage], f, strict=True):
                row = json.loads(line)
                assert row["label"] == case["label"]
                for field in ("seed", "games", "policies"):
                    assert row["job"][field] == case[field]
                assert case["seed"] >= previous
                previous = case["seed"] + len(row["blocks"])
                if game_effect.track(case):
                    comparisons.append((stage, row))
                groups[row["label"]].append(row)
        family = stress_size if stage in STRESS else len(groups)
        result[stage] = {k: estimate(v, rng, family, cfg["bootstrap_replicates"])
                         for k, v in groups.items()}
        for k, v in result[stage].items():
            print(k, v["games"], "%.3f%%" % (v["share"]*100),
                  tuple(round(p*100, 3) for p in v["simultaneous95"]))
    for group in ("primary", "ladder"):
        result[group+"_passed"] = all(r["simultaneous95"][0] > r["equal_share"]
                                      for r in result[group].values())
    stress_results = [row for name in STRESS for row in result[name].values()]
    result["stress_min_lower95"] = min(v["simultaneous95"][0] for v in stress_results)
    result["stress_min_bounded_lower95"] = min(v["hoeffding_lower95"] for v in stress_results)
    result["games"] = sum(v["games"] for s in STAGES for v in result[s].values())
    result["paired_calls"] = game_effect.summarize(comparisons, cfg["bootstrap_replicates"])
    return result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("stage", choices=["plan", *STAGES, "report"])
    p.add_argument("--exe", default="target/release/examples/r4_arena")
    p.add_argument("--dir", type=Path, default=ROOT)
    p.add_argument("--workers", type=int, default=WORKERS)
    args = p.parse_args()
    protocol = args.dir / "protocol.json"
    if args.stage == "plan":
        cfg = plan(args.dir)
        with protocol.open("x", encoding="utf-8") as f:
            print(json.dumps(cfg, indent=2), file=f)
    else:
        cfg = json.loads(protocol.read_text(encoding="utf-8"))
        if args.stage == "report":
            result = report(cfg, args.dir)
            verify_or_save(args.dir / "validation.json", result)
        else:
            for name, value in cfg["sha256"].items():
                if digest(Path(name)) != value:
                    raise RuntimeError(f"{name} differs from the frozen configuration")
            stage_run(args.stage, cfg, args.exe, args.dir, args.workers)


if __name__ == "__main__":
    main()
