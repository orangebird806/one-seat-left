"""Index the actual frozen exports, including earlier teachers used to generate play.

With --runs, match each artifact to an export by content. Without it, verify
every listed artifact and reject missing or unlisted models. Neither mode
needs a GPU or any saved player games.
"""
import argparse
from hashlib import sha256
import json
import math
from pathlib import Path


ROOT = Path("models/round4")
FILE = ROOT / "research/training.json"


def inventory():
    return {p.relative_to(ROOT).as_posix(): {"bytes": p.stat().st_size,
                                            "sha256": sha256(p.read_bytes()).hexdigest()}
            for p in sorted(ROOT.rglob("*.bin"))}


def clean(obj):
    if isinstance(obj, dict):
        return {k: clean(v) for k, v in obj.items() if k not in ("seconds", "out")}
    if isinstance(obj, list):
        return list(map(clean, obj))
    if isinstance(obj, str):
        return obj.removeprefix("training/runs/r4/")
    if isinstance(obj, float) and not math.isfinite(obj):
        # Early teachers did not have examples in every head.
        return None
    return obj


def training_info(path):
    if path.suffix == ".table" or path.name == "eq-check.bin":
        return {"method": "train_equity" if "-td" in path.name else "round_equity"}
    model, number = path.stem.split("-")
    program = dict(reader="train_reader", value="train_value", signals="train_signals", contrast="train_contrast",
                   correct="train_calibration", feint="train_feint")[model]
    settings = json.loads((path.parent / "config.json").read_text())
    metrics = list(map(json.loads, (path.parent / "validation.jsonl").read_text().splitlines()))
    if model == "feint":
        picked = min((row for row in metrics if row["seed"] == int(number)),
                     key=lambda row: row["nll"])
    else:
        picked, = (row for row in metrics if row["epoch"] == int(number))
    return clean({"method": program, "options": settings, "validation": picked})


def build(runs, actual):
    sizes = {a["bytes"] for a in actual.values()}
    found = {}
    for p in sorted(runs.rglob("*")):
        if p.suffix in (".bin", ".table") and p.stat().st_size in sizes and p.is_file():
            found.setdefault(sha256(p.read_bytes()).hexdigest(), p)
    exports = {}
    for row in actual.values():
        path = found[row["sha256"]]
        key = path.relative_to(runs).as_posix()
        row["export"] = key
        if key not in exports:
            exports[key] = training_info(path)
    return {"format": 1, "models": actual, "exports": exports}


def verify(index, actual):
    assert index["format"] == 1
    assert set(index["models"]) == set(actual), "different set of exports"
    assert {v["export"] for v in index["models"].values()} == set(index["exports"])
    for name, row in actual.items():
        entry = index["models"][name]
        assert entry["bytes"] == row["bytes"] and entry["sha256"] == row["sha256"], name


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--runs", type=Path)
    ap.add_argument("--index", type=Path, default=FILE)
    args = ap.parse_args()
    actual = inventory()
    if args.runs:
        index = build(args.runs, actual)
        args.index.write_text(json.dumps(index, indent=2, allow_nan=False) + "\n")
    verify(json.loads(args.index.read_text()), actual)
    print(f"Verified {len(actual)} fourth-generation exports.")


if __name__ == "__main__":
    main()
