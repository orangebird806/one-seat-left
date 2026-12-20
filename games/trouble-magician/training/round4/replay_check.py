"""Check deterministic regeneration of teacher actions and handoff rows.

Use --runs to record a compact fingerprint of the actual development sets.
With no --runs the generators are run in an empty temporary directory and
compared with the published fingerprints. No training caches required.
"""
from argparse import ArgumentParser, Namespace
from workload import WORKERS
import hashlib
from itertools import islice
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from corpus import SOURCES, HELD_OUT, record


def subset(root, name, spec, count):
    with (root / (name + ".jsonl")).open("rb") as f:
        rows = list(islice(f, count))
    assert len(rows) == count
    for i, row in enumerate(rows):
        assert json.loads(row)["seed"] == spec.seed+i
    result = dict(matches=count, first_seed=spec.seed,
                  actions=hashlib.sha256(b"".join(rows)).hexdigest())
    if spec.program == "record_search":
        with (root / (name + ".bin")).open("rb") as fp:
            # Limit the sample even if the corpus has millions of rows.
            prefix = fp.read(4096)
        assert len(prefix) == 4096
        result["handoff_prefix"] = hashlib.sha256(prefix).hexdigest()
    return result


def main():
    p = ArgumentParser(description=__doc__)
    p.add_argument("--runs", type=Path)
    p.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"))
    p.add_argument("--index", type=Path, default=Path("models/round4/research/corpus.json"))
    p.add_argument("--workers", type=int, default=WORKERS)
    p.add_argument("--count", type=int, default=32)
    args = p.parse_args()
    specs = SOURCES | HELD_OUT
    if args.runs:
        rows = {name: subset(args.runs, name, source, args.count)
                for name, source in specs.items()}
        args.index.write_text(json.dumps(rows, indent=2) + "\n")
        return
    expected = json.loads(args.index.read_text())
    assert set(expected) == set(specs)
    failed = []
    with TemporaryDirectory() as work:
        for name, source in specs.items():
            count = expected[name]["matches"]
            opts = Namespace(out=Path(work), limit=count, exe_dir=args.exe_dir,
                             workers=args.workers, handoffs=True)
            record(opts, name, source)
            actual = subset(opts.out, name, source, count)
            if actual != expected[name]:
                failed.append(name)
    if failed:
        raise ValueError(f"Different regenerated decisions for {', '.join(failed)}")
    print("Verified all teacher and audit samples.")


if __name__ == "__main__":
    main()
