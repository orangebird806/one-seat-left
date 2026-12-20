"""Replay complete games against the original expert's binary and frozen weights."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess

from binaries import EXT, ROOT, binary
from promoted_models import cli, read


def match(original, name, n, seed):
    checkpoint, = (ROOT / "models").glob(f"nn-round[23]/{name}.json")
    with ExitStack() as stack:
        sim = stack.enter_context(cli("magician-simulator"))
        sim(op="reset", players=n, seed=seed)
        clients = []
        for seat in range(n):
            old = stack.enter_context(cli("magician-ai", command=[original]))
            new = stack.enter_context(cli("magician-ai"))
            assert old(op="load_network", path=str(checkpoint), seed=seed+seat)["model"] == name
            new(op="reset", version="hard", seed=seed+seat)
            clients.append((old, new))
        for step in range(20000):
            views = [sim(op="observe", seat=s) for s in range(n)]
            if views[0]["phase"] == "finished":
                return step
            actor = views[0]["turn"]
            for (old, new), view in zip(clients, views, strict=True):
                assert old(op="observe", observation=view) == new(op="observe", observation=view)
            old, new = clients[actor]
            decisions = [send(op="decide", observation=views[actor]) for send in (old, new)]
            for d, version in zip(decisions, ("residual-nn-v1/"+name, "r3"), strict=True):
                assert d.pop("version") == version
                d.pop("elapsed_ms")
            assert decisions[0] == decisions[1], (n, seed, step, actor)
            if step % 11 == 0:
                before, after = old(op="snapshot"), new(op="snapshot")
                new(op="restore", agent=after)
                assert before.pop("version") == "planner-v3" and after.pop("version") == "r3"
                assert before == after, (n, seed, step, "memory")
            sim(op="step", seat=actor, action=decisions[0]["action"])
    raise AssertionError("match did not end")


def arena(exe, label, n):
    names = ",".join([label]+["planner-v3"]*(n-1))
    result = subprocess.run([exe, "arena", names, str(40*n), "0", "2608010"],
                            capture_output=True, check=True, encoding="utf-8",
                            env=dict(os.environ, ARENA_RECORD_BLOCKS="1"))
    return json.loads(result.stdout)


def main():
    original = Path(os.environ["MAGICIAN_BASELINE_DIR"]) / ("magician-ai" + EXT)
    names = read("models/nn-round3/promotion.json")["expert_models"]
    for n in range(2, 6):
        count = sum(match(original, names[str(n)], n, 2700900+100*n+s) for s in range(3))
        old, new = arena(original, "expert", n), arena(binary("magician-ai"), "hard", n)
        assert old["configurations"] == new["configurations"]
        assert len(old["rotation_block_win_shares"]) == 40
        assert old["rotation_block_win_shares"] == new["rotation_block_win_shares"]
        for a, b in zip(old["policies"], new["policies"], strict=True):
            for field in ("wins", "mean_score", "decisions", "teacher_overrides"):
                assert a[field] == b[field], (n, field)
        print(n, "players:", names[str(n)], count, "identical decisions,", 40*n, "arena matches")


if __name__ == "__main__":
    main()
