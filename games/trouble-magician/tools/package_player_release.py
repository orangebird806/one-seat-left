"""Build and verify the Windows zip or Linux tarball (pass --platform linux).

Run from the project root after building the release binaries and web/dist.
Existing releases are protected unless --force is given explicitly.
"""
from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import re
import shutil
import subprocess
import tarfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RELEASES = ROOT / "releases"
PACKAGING = ROOT / "packaging"
PROMOTION = ROOT / "models" / "round4" / "promotion.json"
DEFAULT_NAME = "trouble-magician-player-2026-12-20-r4"
BUILTIN_AI = json.loads((PACKAGING / "bots.json").read_text(encoding="utf-8"))["builtin"]


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_text(path: Path, text: str, *, bom: bool = False) -> None:
    path.write_text(text, encoding="utf-8-sig" if bom else "utf-8", newline="\r\n" if bom else "\n")


def write_json(path: Path, value: object) -> None:
    write_text(path, json.dumps(value, ensure_ascii=False, indent=2) + "\n")


def web_files(dist: Path) -> list[str]:
    """Follow both Vite entries, including the answers loaded only after a choice."""
    manifest = json.loads((dist / ".vite/manifest.json").read_text(encoding="utf-8"))
    entries = {"index.html", "lessons.html"}
    files = entries.copy()
    pending = list(entries)
    seen = set()
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        chunk = manifest[key]
        if key in entries and (not chunk.get("isEntry") or
                               chunk["file"] not in (dist / key).read_text(encoding="utf-8")):
            raise ValueError(f"Rebuild the web app: {key} and its manifest do not match.")
        pending.extend(chunk.get("imports", []))
        pending.extend(chunk.get("dynamicImports", []))
        files.add(chunk["file"])
        files.update(chunk.get("css", []))
        files.update(chunk.get("assets", []))
    for name in files:
        if name not in entries and not re.fullmatch(r"assets/[\w.-]+", name):
            raise ValueError(f"Unexpected Vite asset path: {name}")
        path = dist / name
        if not path.is_file() or path.is_symlink() or not path.resolve().is_relative_to(dist.resolve()):
            raise ValueError(f"Missing or invalid web file: {name}")
    return sorted(files)


def check_build(build_dir: Path, suffix: str, *, with_tools: bool = True) -> None:
    shared = [ROOT / "Cargo.toml", ROOT / "Cargo.lock"]
    for crate in ("engine", "ai"):
        shared.extend((ROOT / "crates" / crate / "src").rglob("*.rs"))
        shared.append(ROOT / "crates" / crate / "Cargo.toml")
    lock = ROOT / "resources.lock.json"
    if lock.is_file():
        shared.extend(ROOT / name for name in
                      json.loads(lock.read_text(encoding="utf-8"))["packs"]["models"]["files"])
    else:
        shared.extend((ROOT / "models" / "round4").glob("*.bin"))
    for crate in (("ai", "server", "simulator") if with_tools else ("server",)):
        binary = build_dir / ("magician-" + crate + suffix)
        if not binary.is_file():
            raise SystemExit(f"Missing {binary}. Build magician-{crate} in release mode first.")
        sources = [*(ROOT / "crates" / crate / "src").rglob("*.rs"),
                   ROOT / "crates" / crate / "Cargo.toml"]
        if crate != "simulator":
            sources += shared
        if any(p.stat().st_mtime > binary.stat().st_mtime for p in sources):
            raise SystemExit(f"Rebuild {binary} after the source or model change.")

    web = ROOT / "web"
    dist = web / "dist"
    manifest = dist / ".vite/manifest.json"
    if not manifest.is_file():
        raise SystemExit("Missing web manifest. Run npm run build in web/.")
    sources = [*(web / "src").rglob("*"), web / "index.html", web / "lessons.html",
               web / "vite.config.ts", web / "package.json", ROOT / "LICENSE"]
    if max(p.stat().st_mtime for p in sources if p.is_file()) > manifest.stat().st_mtime:
        raise SystemExit("The built web assets are stale. Run npm run build in web/.")


def check_inputs(build_dir: Path, suffix: str) -> None:
    check_build(build_dir, suffix)
    if not PROMOTION.is_file():
        raise SystemExit("No promotion record. Use package_mentor_preview.py for a development preview.")
    manifest = json.loads(PROMOTION.read_text(encoding="utf-8"))
    if manifest["status"] != "promoted":
        raise SystemExit("The AI lineup has not passed the promotion checks.")
    for row in BUILTIN_AI:
        for n, versions in manifest["lineups"].items():
            actual = row.get("versions_by_players", {}).get(n, row["version"])
            if actual != versions[row["difficulty"]]:
                raise SystemExit(f"Inconsistent difficulty mapping for {n} players.")
    for path, expected in manifest["sha256"].items():
        if sha256(ROOT / path) != expected:
            raise SystemExit(f"Changed since promotion: {path}")


def copy_tools(staging: Path, build_dir: Path, windows: bool) -> None:
    suffix = ".exe" if windows else ""
    engine = "magician-ai" + suffix
    simulator = "magician-simulator" + suffix
    bots = staging / "bots"
    bots.mkdir()
    for filename in (engine, simulator):
        shutil.copy2(build_dir / filename, bots / filename)
    bot_help = (PACKAGING / "bots-readme.txt").read_text(encoding="utf-8")
    settings = (PACKAGING / "bots.json").read_text(encoding="utf-8")
    if not windows:
        bot_help = bot_help.replace("  magician-ai.exe arena", "  ./magician-ai arena").replace(".exe", "")
        settings = settings.replace(".exe", "")
    write_text(bots / "README.txt", bot_help, bom=windows)
    write_text(bots / "bots.json", settings)
    shutil.copy2(ROOT / "docs/SIMULATOR.md", staging / "docs/SIMULATOR.md")


def write_notices(staging: Path, build_dir: Path, windows: bool) -> None:
    """Keep dependency attribution separate from the game's MIT grant."""
    target = "x86_64-unknown-linux-gnu"
    if windows:
        target = ("x86_64-pc-windows-gnu" if "x86_64-pc-windows-gnu" in build_dir.parts
                  else "x86_64-pc-windows-msvc")
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--offline",
        "--filter-platform", target,
    ], cwd=ROOT))
    # Preserve each copyright statement. Consolidate only identical texts.
    notices: dict[str, list[str]] = {}
    for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        for path in sorted(folder.iterdir()):
            if path.is_file() and path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE")):
                label = f"{package['name']} {package['version']}  /  {path.name}"
                notices.setdefault(path.read_text(encoding="utf-8"), []).append(label)
    vite = ROOT / "web/node_modules/vite"
    version = json.loads((vite / "package.json").read_text(encoding="utf-8"))["version"]
    license_text = (vite / "LICENSE.md").read_text(encoding="utf-8")
    notices.setdefault(license_text, []).append(f"Vite {version}  /  LICENSE.md")
    sections = ["Third-party notices · Rust dependencies and Vite"]
    for text, sources in notices.items():
        sections.append("\n".join(sources) + "\n" + "=" * 60 + "\n" + text)
    write_text(staging / "THIRD_PARTY_NOTICES.txt", "\n\n".join(sections), bom=windows)


def copy_runtime(staging: Path, build_dir: Path, windows: bool, *, with_tools: bool = True) -> None:
    server = "magician-server.exe" if windows else "magician-server"
    shutil.copy2(build_dir / server, staging / server)
    shutil.copy2(ROOT / "LICENSE", staging / "LICENSE")
    write_notices(staging, build_dir, windows)
    dist = ROOT / "web/dist"
    target = staging / "web/dist"
    (target / "assets").mkdir(parents=True)
    for name in web_files(dist):
        shutil.copy2(dist / name, target / name)

    if windows:
        for filename in ("launcher.ps1", "玩法说明.txt"):
            write_text(staging / filename, (PACKAGING / filename).read_text(encoding="utf-8"), bom=True)
        for filename in ("启动游戏.bat", "仅本机启动.bat"):
            text = (PACKAGING / filename).read_text(encoding="utf-8")
            (staging / filename).write_text(text, encoding="utf-8", newline="\r\n")
    else:
        shutil.copy2(PACKAGING / "start.sh", staging / "start.sh")
        (staging / "start.sh").chmod(0o755)
        shutil.copy2(PACKAGING / "linux-readme.txt", staging / "玩法说明.txt")
    (staging / "data").mkdir()
    write_text(staging / "data" / "README.txt",
               (PACKAGING / "data-readme.txt").read_text(encoding="utf-8"), bom=windows)
    docs = staging / "docs"
    docs.mkdir()
    for filename in ("API.md", "MENTOR.md", "RULES.md"):
        shutil.copy2(ROOT / "docs" / filename, docs / filename)
    if with_tools:
        copy_tools(staging, build_dir, windows)


def write_version(staging: Path, windows: bool, kind: str, *, version_tag: str | None = None) -> None:
    suffix = ".exe" if windows else ""
    server = "magician-server" + suffix
    engine = "magician-ai" + suffix
    simulator = "magician-simulator" + suffix
    platform = "windows" if windows else "linux"
    now = dt.datetime.now(dt.timezone.utc).replace(microsecond=0)
    version = {
        "name": staging.name,
        "game": "出包魔法师 · 星塔之夜",
        "copyright": "© 2026 orangebird",
        "license": "MIT",
        "release_kind": f"portable-{platform}-{kind}",
        "build_date": now.date().isoformat(),
        "built_at": now.isoformat(),
        "platform": f"{platform}-x86_64",
        "entrypoint": "启动游戏.bat" if windows else "start.sh",
        "local_only_entrypoint": "仅本机启动.bat" if windows else "start.sh",
        "server": server,
        "web": "web/dist",
        "builtin_ai": BUILTIN_AI,
        "notes": [
            "内置 AI 及模型已编译进服务端，创建房间时选择“内置 AI”即可。",
            "启动器默认监听 0.0.0.0 并自动选择空闲端口。" if windows else
            "默认监听 127.0.0.1:3000，可用 BIND_ADDR 修改。",
            "房间存档保存在 data/。升级时请保留存档。",
        ],
    }
    if version_tag:
        version.update(
            version=json.loads((ROOT / "web/package.json").read_text(encoding="utf-8"))["version"],
            tag=version_tag,
            resources_sha256=sha256(ROOT / "resources.lock.json"),
            source=f"https://github.com/orangebird806/one-seat-left/tree/{version_tag}/games/trouble-magician",
        )
    if (staging / "bots").is_dir():
        version.update(bots=f"bots/{engine}", simulator=f"bots/{simulator}")
    write_json(staging / "VERSION.json", version)


def copy_assets(staging: Path, build_dir: Path, windows: bool) -> None:
    copy_runtime(staging, build_dir, windows)
    shutil.copy2(PROMOTION, staging / "bots" / "promotion.json")
    docs = staging / "docs"
    for source in [*(ROOT / "docs").glob("AI*.md"),
                   ROOT / "docs" / "AI-ROUND4.html"]:
        shutil.copy2(source, docs / source.name)
    # Keep the current review's data links usable offline. Include only
    # referenced summaries from the verified release, never training logs.
    verified = json.loads(PROMOTION.read_text(encoding="utf-8"))["sha256"]
    review = (docs/"AI-ROUND4.md").read_text(encoding="utf-8")
    for name in set(re.findall(r"\]\(\.\./(reports/ai/round4/(?:development/)?[\w-]+\.json)\)", review)):
        if name not in verified:
            raise ValueError(f"Unverified review summary: {name}")
        (staging/name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT/name, staging/name)
    write_version(staging, windows, "player")


def archive_and_verify(staging: Path, output: Path, windows: bool) -> None:
    paths = sorted(p for p in staging.rglob("*") if p.is_file())
    checksums = {p.relative_to(staging).as_posix(): sha256(p) for p in paths}
    if any(k.startswith("data/") and k != "data/README.txt" for k in checksums):
        raise ValueError("The release must not contain saved rooms.")
    write_json(staging / "CHECKSUMS.json", checksums)
    paths.append(staging / "CHECKSUMS.json")
    files = {p.relative_to(staging.parent).as_posix(): p for p in paths}
    if windows:
        with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
            for name, path in files.items():
                archive.write(path, name)
        with zipfile.ZipFile(output) as archive:
            if archive.testzip() or set(archive.namelist()) != set(files):
                raise ValueError("Corrupt zip")
            for name, path in files.items():
                if hashlib.sha256(archive.read(name)).hexdigest() != sha256(path):
                    raise ValueError(f"Incorrect zip entry {name}")
    else:
        with tarfile.open(output, "w:gz") as archive:
            for name, path in files.items():
                info = archive.gettarinfo(str(path), arcname=name)
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                with path.open("rb") as src:
                    archive.addfile(info, src)
        with tarfile.open(output, "r:gz") as archive:
            if set(archive.getnames()) != set(files):
                raise ValueError("Incorrect tar contents")
            for name, path in files.items():
                with archive.extractfile(name) as src:
                    if hashlib.sha256(src.read()).hexdigest() != sha256(path):
                        raise ValueError(f"Incorrect tar entry {name}")
                if path.stat().st_mode & 0o111 and not archive.getmember(name).mode & 0o111:
                    raise ValueError(f"Missing executable bit {name}")


def build_release(name: str, build_dir: Path, force: bool, windows: bool) -> tuple[Path, Path]:
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", name):
        raise SystemExit("Use a release name beginning with a letter or digit, followed by letters, digits, ._-")
    staging = ROOT / "target" / "player-release" / name
    output = RELEASES / (name + (".zip" if windows else ".tar.gz"))
    checksum_file = Path(str(output) + ".sha256")
    if (output.exists() or checksum_file.exists() or staging.exists()) and not force:
        raise SystemExit(f"Release already exists. Choose a new --name or pass --force for {name}.")
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir(parents=True)
    RELEASES.mkdir(parents=True, exist_ok=True)
    copy_assets(staging, build_dir, windows)
    archive_and_verify(staging, output, windows)
    checksum_file.write_text(f"{sha256(output)}  {output.name}\n", encoding="ascii")
    return output, checksum_file


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", choices=["windows", "linux"], default="windows")
    parser.add_argument("--name", help="release name without archive extension")
    parser.add_argument("--build-dir", type=Path, help="directory containing release binaries")
    parser.add_argument("--force", action="store_true", help="replace an existing release with the same name")
    args = parser.parse_args()
    windows = args.platform == "windows"
    name = args.name or DEFAULT_NAME + ("" if windows else "-linux-x86_64")
    default = ROOT / "target" / ("x86_64-pc-windows-gnu/release" if windows else "release")
    build_dir = (args.build_dir or default).resolve()
    check_inputs(build_dir, ".exe" if windows else "")
    output, checksum_file = build_release(name, build_dir, args.force, windows)
    print(f"{output} ({output.stat().st_size:,} bytes)")
    print(checksum_file.read_text(encoding="ascii").strip())


if __name__ == "__main__":
    main()
