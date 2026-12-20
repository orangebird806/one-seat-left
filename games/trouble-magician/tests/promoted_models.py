"""Verify the shipped difficulty aliases, historical teachers and frozen ladder."""
from contextlib import contextmanager
import hashlib
import json
import math
import subprocess

from binaries import ROOT, binary, promoted


def read(path):
    return json.loads((ROOT / path).read_text(encoding="utf-8"))


@contextmanager
def cli(name, *, command=None, cwd=None):
    with subprocess.Popen(command or [binary(name)], cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          encoding="utf-8") as process:
        def send(**command):
            print(json.dumps(command), file=process.stdin, flush=True)
            result = json.loads(process.stdout.readline())
            assert "error" not in result, result
            return result

        try:
            yield send
        finally:
            process.stdin.close()
            assert process.wait(timeout=15) == 0


def arena(names):
    result = subprocess.run([binary("magician-ai"), "arena", ",".join(names),
                             str(len(names)), "0", "42500000"],
                            capture_output=True, check=True, encoding="utf-8")
    result = json.loads(result.stdout)
    assert math.isclose(sum(row["win_share"] for row in result["policies"]), 1.)
    return result


def main():
    manifest = promoted()
    assert manifest["status"] == "promoted"
    ratings = read("reports/ai/round4/ratings.json")
    legacy = read("models/nn-round3/promotion.json")["expert_models"]
    packaged = {a["difficulty"]: a for a in read("packaging/bots.json")["builtin"]}
    assert packaged["hard"]["models_by_players"] == legacy
    for path, expected in manifest["sha256"].items():
        assert hashlib.sha256((ROOT / path).read_bytes()).hexdigest() == expected, path
    with cli("magician-simulator") as sim, cli("magician-ai") as ai:
        for n in range(2, 6):
            key = str(n)
            names = manifest["lineups"][key]
            assert names["expert"] == "expectimax-v4" and names["easy"] == "apprentice-v2"
            assert set(names) == {"easy", "normal", "hard", "expert"}
            assert len(set(names.values())) == 4
            league = ratings[key]
            low = league["versions"][names["easy"]]["elo"]
            assert names["hard"] == "r3"
            assert league["fixed"] == {k: v for k, v in names.items() if k != "normal"}
            high = league["versions"]["r3"]["elo"]
            assert low == 1000 and league["versions"][names["expert"]]["elo"] > high > low
            target = (low + high) / 2
            assert abs(league["targets"]["normal"] - target) < 0.0002
            assert names["normal"] == league["closest"]["normal"][0]["version"]
            gap = abs(league["versions"][names["normal"]]["elo"] - target)
            alternatives = [abs(league["versions"][label]["elo"] - target)
                            for label in manifest["eligible"]]
            assert gap <= min(alternatives) + .0002
            sim(op="reset", players=n, seed=96775+n)
            frame = sim(op="observe", seat=0)
            assert frame["turn"] == 0
            for label, concrete in names.items():
                config = packaged[label]
                assert config.get("versions_by_players", {}).get(key, config["version"]) == concrete
                states = []
                for version in [label, concrete]:
                    ai(op="reset", version=version, seed=876)
                    result = ai(op="decide", observation=frame)
                    result.pop("elapsed_ms")
                    assert result["action"] in frame["legal_actions"]
                    assert result["version"] == concrete
                    snapshot = ai(op="snapshot")
                    assert snapshot["version"] == concrete
                    ai(op="restore", agent=snapshot)
                    assert ai(op="snapshot") == snapshot
                    states.append((result, snapshot))
                assert states[0] == states[1], (key, label, concrete)
            line = (["expert", "r3", "normal", "hard", "easy"])[:n]
            table = arena(line)
            assert table["configurations"][1]["network"]["id"] == legacy[key]
            assert [p["version"] for p in table["policies"]] == [names.get(s, s) for s in line]
            controls = (["hard", "normal", "easy", "expert", "normal"])[:n]
            actual = arena(controls)
            assert actual["configurations"][0]["network"]["id"] == legacy[key]
            baseline = arena([names[s] for s in controls])
            assert actual["configurations"] == baseline["configurations"]
            assert [p["wins"] for p in actual["policies"]] == [p["wins"] for p in baseline["policies"]]
    print("Verified the promotion, normal midpoint, original expert, aliases, budgets and snapshots on 2–5 seats")


if __name__ == "__main__":
    main()
