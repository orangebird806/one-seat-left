"""Publish a tested lineup locally. Refuse partial or mismatched results."""
import json
from pathlib import Path
import subprocess
import sys

import audit_bluff
import hiding_effect
import matchups
from ladder import ELIGIBLE, HARD, EXPERT, STANDARD, LOCK, files, locked_levels
from validate import ROOT, MODELS, STAGES, LEVELS, digest, plan, report

LABELS = ["简单", "标准", "困难", "血月"]


def encode(value):
    return json.dumps(value, indent=2, ensure_ascii=False) + "\n"


def packaged(lineups):
    rows = []
    for level, label in zip(LEVELS, LABELS, strict=True):
        versions = {key: settings[level] for key, settings in lineups.items()}
        row = {"difficulty": level, "label": label}
        if len(set(versions.values())) == 1:
            row["version"] = versions["4"]
        else:
            row.update(version="by-player-count", versions_by_players=versions)
        if level == "hard":
            row["models_by_players"] = json.loads(
                Path("models/nn-round3/promotion.json").read_text())["expert_models"]
        rows.append(row)
    return dict(builtin=rows, engine="magician-ai.exe",
                note="四档 AI 已编译进 magician-server.exe。首页可以直接选择「血月挑战」或「学习模式」。")


def selected(ratings, names):
    field = {}
    for n, lineup in names.items():
        league = ratings[n]
        records = league["versions"]
        if not ELIGIBLE.issubset(records):
            raise ValueError(f"Incomplete screening of {n}-seat candidates")
        if (lineup["expert"] != EXPERT or lineup["easy"] != "apprentice-v2" or
                lineup["hard"] != HARD):
            raise ValueError("The published endpoints changed")
        points = {level: records[name]["elo"] for level, name in lineup.items()}
        if not (points["easy"] < points["normal"] < points["hard"] < points["expert"]):
            raise ValueError("No ordered ladder")
        target = (points["easy"] + points["hard"])/2
        nearest = min(abs(records[name]["elo"]-target) for name in ELIGIBLE)
        if abs(target - points["normal"]) > nearest + .0002:
            raise ValueError("Not the nearest measured policy to the easy/hard midpoint")
        field[n] = points
    return field


def check_binary(lineups):
    exe = "target/release/magician-ai"
    for key, levels in lineups.items():
        n = int(key)
        for batch in (LEVELS, list(reversed(LEVELS))):
            roster = (batch*2)[:n]
            data = subprocess.check_output([exe, "arena", ",".join(roster), key, "0", str(96171+n)],
                                           text=True)
            resolved = [r["version"] for r in json.loads(data)["policies"]]
            expected = [levels[label] for label in roster]
            if resolved != expected:
                raise ValueError(f"{n} players: build has {resolved} instead of {expected}")


def main():
    protocol = json.loads((ROOT / "protocol.json").read_text())
    if protocol != plan(ROOT):
        raise ValueError("The source, models or test design have changed since registration")
    result = report(protocol, ROOT)
    if not result["primary_passed"] or not result["ladder_passed"]:
        raise ValueError("Independent comparisons do not support promotion")
    if result != json.loads((ROOT / "validation.json").read_text()):
        raise ValueError("The reported results do not match the recorded deals")
    lineups = protocol["lineups"]
    ratings = json.loads((ROOT / "ratings.json").read_text())
    if locked_levels(ratings) != json.loads(LOCK.read_text()):
        raise ValueError("The first three difficulties are frozen")
    points = selected(ratings, lineups)
    check_binary(lineups)
    evidence = files(["reference", "expert-reference", *STANDARD, *STAGES])
    variant, sources = audit_bluff.verify(ROOT)
    if hiding_effect.report(ROOT, protocol, variant) != json.loads((ROOT/"hiding.json").read_text()):
        raise ValueError("The concealment control differs from the measured results")
    bluff, example = audit_bluff.reports(sources)
    if (bluff != json.loads((ROOT/"bluff.json").read_text()) or
            example != json.loads((ROOT/"dragon-example.json").read_text())):
        raise ValueError("The paired feint evidence does not match its individual histories")
    for additional, file in [(False, "matchups.json"), (True, "combined.json")]:
        matrix = matchups.analyze(ROOT/"development", matchups.GAMES, additional)
        if matrix != json.loads((ROOT/"development"/file).read_text()):
            raise ValueError("The reported roster comparisons differ from the recorded games")
        if additional and matrix["selection"]["chosen"] != variant:
            raise ValueError("The tested expert differs from the selected four-player strategy")
    evidence += [ROOT / k for k in ["protocol.json", "validation.json", "ratings.json",
                                    "hiding.json", hiding_effect.FILE,
                                    "calibration.json", "bluff.json", "dragon-example.json",
                                    "bluff-league.jsonl.gz", "bluff-specialist.jsonl.gz"]]
    evidence += sorted((ROOT/"development").glob("*.json*"))
    evidence += [MODELS/"research/training.json", MODELS/"research/corpus.json"]
    evidence += sorted(Path("training/round4").glob("*.py"))
    evidence += sorted(Path("crates/ai/examples").rglob("*.rs"))
    evidence += [Path("crates/server/src/main.rs"), Path("crates/ai/Cargo.toml"), Path("Cargo.lock")]
    subprocess.run([sys.executable, "tools/round4_report.py", "--check"], check=True)
    evidence += [Path("tools/round4_report.py"), Path("tools/round4_report.html"),
                 Path("docs/AI-ROUND4.html")]
    hashes = {**protocol["sha256"], **{p.as_posix(): digest(p) for p in evidence}}
    settings = Path("packaging/bots.json")
    settings.write_text(encode(packaged(lineups)), encoding="utf-8")
    hashes[settings.as_posix()] = digest(settings)
    manifest = dict(
        status="promoted", ruleset="standard-1", lineups=lineups, elo=points,
        eligible=sorted(ELIGIBLE), promotion_games=result["games"],
        previous_expert="r3", expert=EXPERT,
        four_player_policy=variant, development_id=matchups.ALL_POLICIES[variant],
        hiding_control="reports/ai/round4/hiding.json",
        bluff_audit=dict(matches=bluff["matches"], eligible=bluff["eligible"],
                         selected=bluff["selected"], path="reports/ai/round4/bluff.json"),
        criterion=protocol["primary_success"],
        primary={n: {key: r[key] for key in ("share", "games", "deals", "simultaneous95")}
                 for n, r in result["primary"].items()},
        ratings="reports/ai/round4/ratings.json",
        validation="reports/ai/round4/validation.json",
        sha256=dict(sorted(hashes.items())),
    )
    (MODELS / "promotion.json").write_text(encode(manifest), encoding="utf-8")
    print(encode(points))


if __name__ == "__main__":
    main()
