"""Locate a matching set of locally built executables and the promoted seats."""
import json
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXT = ".exe" if os.name == "nt" else ""


def binary(name):
    if name == "magician-ai" and os.environ.get("MAGICIAN_AI_EXE"):
        return Path(os.environ["MAGICIAN_AI_EXE"]).resolve()
    preferred = os.environ.get("MAGICIAN_BIN_DIR")
    folders = [preferred] if preferred else [
        "target/release", "target/x86_64-pc-windows-gnu/release",
        "target/debug", "target/x86_64-pc-windows-gnu/debug"]
    for folder in folders:
        path = ROOT / folder / (name + EXT)
        if path.is_file():
            return path
    raise FileNotFoundError(f"Build {name} first, or set MAGICIAN_BIN_DIR")


def promoted():
    return json.loads((ROOT / "models/round4/promotion.json").read_text(encoding="utf-8"))


def seat_versions():
    """Room tests also work in the interval before the full AI evaluation."""
    frozen = json.loads((ROOT / "models/round4/levels.json").read_text(encoding="utf-8"))["players"]
    versions = {n: dict(row["versions"], expert="expectimax-v4") for n, row in frozen.items()}
    if (ROOT / "models/round4/promotion.json").is_file():
        assert promoted()["lineups"] == versions
    settings = json.loads((ROOT / "packaging/bots.json").read_text(encoding="utf-8"))["builtin"]
    assert [s["label"] for s in settings] == ["简单", "标准", "困难", "血月"]
    for n, lineup in versions.items():
        assert {s["difficulty"]: s.get("versions_by_players", {}).get(n, s["version"])
                for s in settings} == lineup
    return versions


def clean_env(**overrides):
    env = {k: v for k, v in os.environ.items() if k != "EXPERT_MODEL"
           and not k.startswith("EXPERT_MODEL_")}
    return dict(env, **overrides)
