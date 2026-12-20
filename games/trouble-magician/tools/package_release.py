"""Package the versioned offline player. See package_mentor_preview.py for development builds.

Stage files from a fresh directory. No running server data or historical
release directories are included in the package.
"""
from __future__ import annotations

import argparse
import json
import re
import tempfile
from pathlib import Path

import resources
from package_player_release import (
    BUILTIN_AI, RELEASES, ROOT, archive_and_verify, check_build, copy_runtime,
    sha256, write_json, write_version,
)

LEVELS = ROOT / "models" / "round4" / "levels.json"


def verify_levels() -> dict:
    levels = json.loads(LEVELS.read_text(encoding="utf-8"))
    if [row["label"] for row in BUILTIN_AI] != ["简单", "标准", "困难", "血月"]:
        raise ValueError("Unexpected player-facing difficulty labels")
    if set(levels["players"]) != {"2", "3", "4", "5"}:
        raise ValueError("Missing supported AI player count")
    for n, plan in levels["players"].items():
        lineup = {p["difficulty"]: p.get("versions_by_players", {}).get(n, p["version"])
                  for p in BUILTIN_AI}
        if lineup != dict(plan["versions"], expert="expectimax-v4"):
            raise ValueError(f"Wrong lineup for {n} players")
    return levels


def release_tag() -> str:
    # A source update may reuse byte-identical assets from an earlier release.
    version = json.loads((ROOT / "web/package.json").read_text(encoding="utf-8"))["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a three-part game version")
    if f'version = "{version}"' not in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        raise ValueError("Server and web versions do not match")
    return "v" + version


def package(platform: str, build: Path, destination: Path | None, *, preview: bool = False,
            with_tools: bool = False) -> tuple[Path, Path]:
    windows = platform == "windows"
    check_build(build, ".exe" if windows else "", with_tools=with_tools)
    levels = verify_levels()
    if not preview and with_tools:
        raise ValueError("Player releases contain only the server, launchers, website and instructions")
    if not preview:
        resources.ensure(check=True)
    tag = None if preview else release_tag()
    variant = "player" if tag else ("mentor-preview" if with_tools else "mentor-play")
    name = f"trouble-magician-{tag or variant}-{platform}-x86_64"
    destination = destination or (RELEASES / tag if tag else RELEASES)
    destination.mkdir(parents=True, exist_ok=True)
    output = destination / (name + (".zip" if windows else ".tar.gz"))
    checksum = output.with_name(output.name + ".sha256")
    if output.exists() or checksum.exists():
        raise SystemExit(f"{name} already exists. Select a fresh --output-dir.")
    # Use a clean directory even if there is a live preview named 'name'.
    # Publish only the completed archive and checksum. Never unpack here.
    with tempfile.TemporaryDirectory(prefix="mentor-build-") as tmp, \
         tempfile.TemporaryDirectory(prefix=".mentor-verify-", dir=destination) as pending:
        base = Path(tmp) / name
        base.mkdir()
        copy_runtime(base, build, windows, with_tools=with_tools)
        if with_tools:
            write_json(base / "bots/levels.json", levels)
        write_version(base, windows, variant, version_tag=tag)
        staged = Path(pending)/output.name
        archive_and_verify(base, staged, windows)
        digest = Path(pending)/checksum.name
        digest.write_text(f"{sha256(staged)}  {output.name}\n", encoding="ascii")
        staged.replace(output)
        digest.replace(checksum)
    return output, checksum


def main(*, preview=False) -> None:
    parser = argparse.ArgumentParser(description="Package a classroom preview" if preview else __doc__)
    parser.add_argument("--platform", required=True, choices=("linux", "windows"))
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--build-dir", type=Path)
    parser.set_defaults(with_tools=False)
    if preview:
        parser.add_argument("--with-tools", action="store_true",
                            help="also include the standalone AI and simulator for offline evaluation")
    opts = parser.parse_args()
    target = "x86_64-pc-windows-gnu/release" if opts.platform == "windows" else "release"
    binaries = opts.build_dir or ROOT/"target"/target
    path, sums = package(opts.platform, binaries, opts.output_dir,
                         preview=preview, with_tools=opts.with_tools)
    print(f"{path} ({path.stat().st_size:,} bytes)")
    print(sums.read_text(encoding="ascii").strip())


if __name__ == "__main__":
    main()
