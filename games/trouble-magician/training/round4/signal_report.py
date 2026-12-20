"""Intent-to-treat and selected-feint estimates on same-deal interventions."""
from collections import defaultdict
import argparse
import json
import math
from pathlib import Path


def summarize(rows):
    if not rows:
        return None

    def mean(fn):
        return sum(fn(r) for r in rows) / len(rows)

    def effect(a, b, who="caller"):
        def change(r):
            return r[a][who] - r[b][who]
        avg = mean(change)
        groups = defaultdict(float)
        for r in rows:
            groups[r["seed"]] += change(r) - avg
        n = len(groups)
        se = math.sqrt(sum(z*z for z in groups.values()) * n/(n-1))/len(rows) if n > 1 else None
        return {"mean": avg, "cluster_se": se}

    return {
        "positions": len(rows), "matches": len({r["seed"] for r in rows}),
        "ordinary": mean(lambda r: r["ordinary"]["caller"]),
        "feint": mean(lambda r: r["feint"]["caller"]),
        "ignore": mean(lambda r: r["ignore"]["caller"]),
        "dragon_share_ignoring": mean(lambda r: r["ignore"]["reply"] == 1),
        "dragon_share_with_feint": mean(lambda r: r["feint"]["reply"] == 1),
        "switched_away": sum(r["ignore"]["reply"] == 1 and r["feint"]["reply"] != 1 for r in rows),
        "all_branches_terminal": sum(all(r[k]["terminal"] for k in ("ordinary", "feint", "ignore"))
                                     for r in rows),
        "feint_minus_ordinary": effect("feint", "ordinary"),
        "feint_minus_ignore": effect("feint", "ignore"),
        "target_feint_minus_ordinary": effect("feint", "ordinary", "target"),
    }


def analyze(path):
    with path.open() as f:
        rows = [json.loads(line) for line in f]
    return {"eligible": summarize(rows), "selected": summarize([r for r in rows if r["called"]]),
            "passed": summarize([r for r in rows if not r["called"]])}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("trials", type=Path, nargs="+")
    p.add_argument("--out", type=Path)
    args = p.parse_args()
    report = {path.stem: analyze(path) for path in args.trials}
    if args.out:
        args.out.write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    else:
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
