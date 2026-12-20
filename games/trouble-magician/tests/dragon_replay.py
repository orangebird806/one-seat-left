"""Replay a real counterfactual using the shipped simulator and expert CLI.

The two agents are fed only seat observations. The scorekeeper uses the
simulator's snapshot to rewind to the exact same deal between branches.
"""
import json
import math
from pathlib import Path
import sys

from binaries import ROOT
from promoted_models import cli


def action(code):
    if code == 0:
        return {"type": "stop"}
    if 1 <= code <= 8:
        return {"type": "cast", "spell": code}
    if 9 <= code <= 12:
        return {"type": "take_secret", "index": code-9}
    assert code == 13
    return {"type": "next_round"}


def replay(sample, client=cli):
    a, b = sample["actor"], sample["target"]
    seed = sample["seed"]
    dragon = action(1)
    with (client("magician-simulator") as sim, client("magician-ai") as caller,
          client("magician-ai") as listener):
        sim(op="reset", players=4, seed=seed)
        for i, bot in [(a, caller), (b, listener)]:
            bot(op="reset", version="expert", seed=((seed*17994403) ^ (33881*(i+1))) % 2**64)
        assert len(sample["history"]) == sample["seq"]
        for code in sample["history"]:
            for i, bot in [(a, caller), (b, listener)]:
                view = sim(op="observe", seat=i)
                assert view["players"][i]["hand"] is None
                bot(op="observe", observation=view)
            sim(op="step", seat=view["turn"], action=action(code))

        obs = sim(op="observe", seat=a)
        assert obs["turn"] == a and obs["sequence"] == sample["seq"]
        assert obs["players"][a]["hand"] is None
        assert 1 in obs["players"][b]["hand"] and obs["players"][a]["hp"] > 3
        assert [p["score"] for p in obs["players"]] == sample["scores"]
        assert [p["hp"] for p in obs["players"]] == sample["hp"]
        decision = caller(op="decide", observation=obs)
        assert decision["action"] == dragon and decision["probabilities"][1] == 0.
        comparisons = {item["action"]["spell"]: item for item in decision["estimates"]}
        assert set(comparisons) == {1, sample["usual_action"]}
        assert comparisons[1]["value"] > comparisons[sample["usual_action"]]["value"]
        assert comparisons[1]["visits"] == sample["forecast"]["trials"]

        # The defending listener has the same prior as the trusting variant
        # at the start of this isolated intervention only if history permits.
        # Verify the actual deployed guard, and replay every other branch.
        snap = sim(op="snapshot")
        listener(op="observe", observation=sim(op="observe", seat=b))
        sim(op="step", seat=a, action=dragon)
        view = sim(op="observe", seat=b)
        assert view["turn"] == b
        assert view["players"][b]["hand"] is None and view["last_transition"]["success"] is False
        assert sample["hp"][a]-view["players"][a]["hp"] == sample["branches"]["guard"]["feint"]["damage"]
        guard = listener(op="decide", observation=view)
        response = sample["branches"]["guard"]["feint"]
        assert guard["action"] == action(response["reply"]) == dragon
        assert math.isclose(guard["probabilities"][1], response["guess"], rel_tol=1e-6, abs_tol=1e-7)
        for branches in sample["branches"].values():
            for trace in branches.values():
                sim(op="restore", state=snap)
                turn = a
                for code in trace["actions"]:
                    state = sim(op="step", seat=turn, action=action(code))
                    turn = state["turn"]
                assert state["phase"] == "finished" and state["winners"] == trace["winner"]
        trust = sample["branches"]["trust"]
        assert trust["ordinary"]["winner"] == trust["ignore"]["winner"] == [b]
        assert trust["ignore"]["reply"] == 1 and trust["feint"]["reply"] != 1
        assert trust["feint"]["winner"] == [a] and response["winner"] == [b]
    print(f"Verified the deliberate miss, defensive answer and nine full branches at {seed}/{sample['seq']}")


if __name__ == "__main__":
    path = Path(sys.argv[1]) if len(sys.argv)>1 else ROOT/"reports/ai/round4/dragon-example.json"
    replay(json.loads(path.read_text(encoding="utf-8")))
