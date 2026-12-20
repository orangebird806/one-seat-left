"""Are known misses worth considering even outside the unique dragon?

Development only. Test the spell that is the next seat's only immediate
winning call both before and after a one-point backfire. Compare ordinary
play with a forced miss and with identical damage but no soft signal.
"""
import argparse
from collections import Counter, defaultdict
import gzip
import json
import math
from pathlib import Path
import shutil
import subprocess
import tempfile

from corpus import SOURCES
from matchups import MODELS, OUT, environment
from sensitivity import POOLS
from workload import WORKERS

POLICY = "owl:hold:adjust-100:field-68:reach:candidate:v2:mix:5:10:120:25"
GAMES = {name: SOURCES[name+"-test"].games for name in POOLS}


def summarize(rows):
    if not rows:
        return {"cases": 0}
    n = len(rows)

    def change(outcome, control, field="caller"):
        return outcome["feint"][field]-outcome[control][field]

    def paired(control, field="caller"):
        values = [change(r, control, field) for r in rows]
        effect = sum(values)/n
        # Ratio of totals with the whole match as a cluster. Group
        # repeated eligible decisions before squaring their residuals.
        residual = defaultdict(float)
        for r, x in zip(rows, values, strict=True):
            residual[r["seed"]] += x-effect
        m = len(residual)
        se = math.sqrt(sum(x*x for x in residual.values())*m/(m-1))/n if m > 1 else None
        return dict(effect=effect, se=se, better=sum(x > 0 for x in values),
                    worse=sum(x < 0 for x in values))

    deterred = [r for r in rows if r["ignore"]["reply"] == r["spell"] != r["feint"]["reply"]]
    return dict(cases=n, matches=len({r["seed"] for r in rows}),
                caller={k: sum(r[k]["caller"] for r in rows)/n for k in ("ordinary", "feint", "ignore")},
                target_calls={k: sum(r[k]["reply"] == r["spell"] for r in rows) for k in ("feint", "ignore")},
                deterred=len(deterred),
                deterred_and_improved=sum(change(r, "ordinary") > 0 for r in deterred),
                net=paired("ordinary"), information=paired("ignore"), next_seat=paired("ordinary", "target"))


def analyze(folder):
    rows = []
    followup = []
    eligible = 0
    seen = set()
    for name in POOLS:
        with gzip.open(folder/f"divert-{name}.jsonl.gz", "rt") as f:
            sample = list(map(json.loads, f))
        stats = sample.pop()
        assert stats["matches"] == GAMES[name] and stats["policy"] == POLICY
        assert len(sample) == stats["selected"] <= stats["eligible"]
        eligible += stats["eligible"]
        first = SOURCES[name+"-test"].seed
        for r in sample:
            assert first <= r["seed"] < first+GAMES[name]
            key = r["seed"], r["seq"]
            assert key not in seen
            seen.add(key)
            s = r["spell"]
            assert r["hp"] >= 2 and 2 <= s <= 8 and s in r["hand"]
            assert r["ordinary"]["actions"][0] == r["usual"] != s
            for branch in ("feint", "ignore"):
                v = r[branch]
                assert v["actions"][:2] == [s, v["reply"]] and v["damage"] == 1
                if v["reply"] == s:
                    assert v["target"] == 1. and v["terminal"]
            for branch in ("ordinary", "feint", "ignore"):
                v = r[branch]
                for k, seat in (("caller", r["actor"]), ("target", (r["actor"]+1) % 4)):
                    assert math.isclose(v[k], int(seat in v["winner"])/len(v["winner"]))
        rows += sample
        followup += [r for r in sample if r["seed"] >= first+2000]
    return dict(matches=sum(GAMES.values()), policy=POLICY, sole_threats=eligible,
                spells={str(k): v for k, v in sorted(Counter(r["spell"] for r in rows).items())},
                all=summarize(rows), low_equity=summarize([r for r in rows if r["estimate"] < .1]),
                followup_low_equity=summarize([r for r in followup if r["estimate"] < .1]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--collect", type=Path)
    source.add_argument("--data", type=Path)
    parser.add_argument("--exe", type=Path, default=Path("target/release/examples/backfire"))
    parser.add_argument("--workers", type=int, default=WORKERS)
    parser.add_argument("--out", type=Path, default=OUT)
    args = parser.parse_args()
    if args.data or args.collect:
        with tempfile.TemporaryDirectory() as tmp:
            for name in POOLS:
                path = (args.collect or Path(tmp))/f"divert-{name}.jsonl"
                if args.data:
                    subprocess.run([args.exe, args.data/(name+"-test.jsonl"), path, str(GAMES[name]),
                                    str(args.workers), POLICY, "--divert"],
                                   check=True, env=environment(MODELS/"signals.bin"))
                with path.open("rb") as src, gzip.GzipFile(args.out/(path.name+".gz"), "xb", mtime=0) as dst:
                    shutil.copyfileobj(src, dst)
    result = analyze(args.out)
    path = args.out/"other-calls.json"
    if args.data or args.collect:
        with path.open("x") as out:
            print(json.dumps(result, allow_nan=False, indent=2), file=out)
    elif result != json.loads(path.read_text()):
        raise ValueError("non-dragon interventions differ")
    print("Verified", result["all"]["cases"], "paired non-dragon declarations.")


if __name__ == "__main__":
    main()
