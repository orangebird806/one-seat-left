"""End-to-end check of the selective dragon call on held-out histories.

With --run, compare every eligible position to the embedded policy and
simulate even the feints it declined. The three branches for each listener
share the same state and the same future random streams at the decision.
Without --run, verify and rescore the published traces without running games.
"""
import argparse
from contextlib import ExitStack
import hashlib
from itertools import islice
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import intervention
import results
from corpus import HELD_OUT
from matchups import ALL_POLICIES as POLICIES, MODELS, environment
from validate import ROOT
from workload import WORKERS


def policies(variant):
    full = POLICIES[variant]
    # intervention adds "signal:" for the speaker and omits it on the
    # ordinary branch. Keep both experimental listeners identical except
    # for the prior probability of a deliberate miss.
    ordinary = full.replace("signal:", "", 1)
    guard = ordinary.replace("feint:", "", 1)
    trust = guard.replace("guard-aware", "mix")
    assert guard != trust and "signal:" not in ordinary
    return [ordinary, trust, guard]


def collect(args, key, source, specs, env, cache, out, batch_size=2500):
    """A source match never straddles chunks. Keep the original order and one footer."""
    def compute():
        with TemporaryDirectory() as tmp:
            path = Path(tmp)/"matches.jsonl"
            path.write_bytes(chunk)
            raw = Path(tmp)/"positions.jsonl"
            subprocess.run([args.exe, path, raw, str(len(lines)), str(args.workers), *specs, "--all"],
                           check=True, env=env)
            return raw.read_bytes()

    total = dict(matches=0, eligible=0, selected=0)
    with (args.data/(key+".jsonl")).open("rb") as f:
        while lines := list(islice(f, batch_size)):
            for i, line in enumerate(lines, total["matches"]):
                data = json.loads(line)
                assert data["seed"] == source.seed+i and len(data["styles"]) == 4
            chunk = b"".join(lines)
            job = dict(all_positions=True, policies=specs, histories=hashlib.sha256(chunk).hexdigest())
            body, _, footer = cache.batch(job, compute).rstrip(b"\n").rpartition(b"\n")
            info = json.loads(footer)
            assert info["matches"] == len(lines) and info["policies"] == specs
            assert info["all_positions"] and info["checked_embedded"]
            assert info["eligible"] == (body.count(b"\n")+1 if body else 0)
            if body:
                print(body.decode("utf-8"), file=out)
            for k in total:
                total[k] += info[k]
            print(key, total, flush=True)
    assert total["matches"] == source.games
    print(json.dumps(dict(info, **total), separators=(",", ":"), sort_keys=True), file=out)


def run(args):
    args.out.mkdir(parents=True, exist_ok=True)
    env = environment(MODELS/"signals.bin")
    env["TM_CHECK_EMBEDDED"] = "1"
    specs = policies(args.run)
    cache = results.Restart(args.exe, env)
    with ExitStack() as stack:
        buffers = {k: stack.enter_context(results.records(output(args.out, k))) for k in HELD_OUT}
        for key, source in HELD_OUT.items():
            collect(args, key, source, specs, env, cache, buffers[key])
    cache.clear()


def output(folder, key):
    return folder/(key.replace("audit-", "bluff-")+".jsonl.gz")


def verify(folder, requested=None):
    sources = []
    variant = requested
    for key, spec in HELD_OUT.items():
        rows, info = intervention.read(output(folder, key))
        assert info["matches"] == spec.games and info["checked_embedded"] and info["all_positions"]
        assert all(spec.seed <= row["seed"] < spec.seed+spec.games for row in rows)
        if variant is None:
            variant, = [v for v in POLICIES if policies(v) == info["policies"]]
        assert info["policies"] == policies(variant)
        sources.append((rows, info))
    return variant, sources


def impacts(sources, selected):
    """Keep observed wins, losses and gains for uninvolved seats separate.

    On one deal a positive difference may just be the result of different
    future draws. Counts are descriptive. Use paired averages for inference.
    """
    rows = [r for group, _ in sources for r in group if not selected or r["chosen"]]
    result = {}
    for listener in intervention.LISTENERS:
        counts = dict(better=0, worse=0, unchanged=0, better_than_both_controls=0,
                      deters_dragon_and_improves=0, deters_dragon_without_improving=0)
        for r in rows:
            b = r["branches"][listener]
            actual = b["feint"]["caller"]
            normal = b["ordinary"]["caller"]
            counts["better" if actual > normal else "worse" if actual < normal else "unchanged"] += 1
            counts["better_than_both_controls"] += int(actual > max(normal, b["ignore"]["caller"]))
            if b["ignore"]["reply"] == 1 and b["feint"]["reply"] != 1:
                counts["deters_dragon_and_improves" if actual > normal
                       else "deters_dragon_without_improving"] += 1
        if rows:
            counts["remaining_share"] = {
                k: sum(1.-r["branches"][listener][k]["caller"]-r["branches"][listener][k]["target"]
                       for r in rows)/len(rows) for k in intervention.BRANCHES}
        result[listener] = counts
    return result


def reports(sources):
    """Two fixed populations. In both, only the first action is forced.

    The conditional experiment uses the decision made before the observed
    die roll. The broader one tests taking every eligible opportunity.
    """
    chosen = [([r for r in rows if r["chosen"]], dict(info, all_positions=False))
              for rows, info in sources]
    report = intervention.analyze(chosen)
    report["impacts"] = impacts(sources, True)
    report["all_eligible"] = intervention.analyze(sources)
    report["all_eligible"]["impacts"] = impacts(sources, False)
    return report, intervention.example(chosen)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run", choices=POLICIES)
    ap.add_argument("--exe", type=Path, default=Path("target/release/examples/intervention"))
    ap.add_argument("--data", type=Path)
    ap.add_argument("--out", type=Path, default=ROOT)
    ap.add_argument("--workers", type=int, default=WORKERS)
    args = ap.parse_args()
    if args.run:
        if not args.data or args.workers <= 0:
            ap.error("supply --data and a positive number of workers")
        run(args)
    variant, sources = verify(args.out, args.run)
    report, example = reports(sources)
    for name, result in [("bluff.json", report), ("dragon-example.json", example)]:
        path = args.out/name
        if args.run:
            with path.open("x", encoding="utf-8") as f:
                print(json.dumps(result, indent=2, allow_nan=False), file=f)
        elif result != json.loads(path.read_text()):
            raise ValueError(f"{path} differs from the replay results")
    print(variant, report["matches"], "matches,", report["eligible"], "opportunities,",
          report["selected"], "deliberate misses")


if __name__ == "__main__":
    main()
