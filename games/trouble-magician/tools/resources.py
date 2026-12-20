"""Fetch or verify the exact resources from the tagged Trouble Magician release.

Only regular files named in resources.lock.json are ever installed. No archive
is extracted in-place. A valid checkout does not need a network connection.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import re
import sys
import tempfile
import time
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "resources.lock.json"
RELEASES = "https://github.com/orangebird806/one-seat-left/releases/download"
DEFAULT = ("models", "art")
ALL = (*DEFAULT, "test-models")


def digest(data: bytes) -> dict:
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def load_lock() -> dict:
    spec = json.loads(LOCK.read_text(encoding="utf-8"))
    if not re.fullmatch(r"v\d+\.\d+(?:\.\d+)?", spec["tag"]) or set(spec["packs"]) != set(ALL):
        raise ValueError("Invalid release tag or resource groups")
    seen = set()
    for group, pack in spec["packs"].items():
        if pack["name"] != f"trouble-magician-{spec['tag']}-{group}.zip" or not pack["files"]:
            raise ValueError(f"Invalid archive name or empty group: {group}")
        for file in pack["files"]:
            prefix = "web/src/art/" if group == "art" else "models/"
            if (not file.startswith(prefix) or not re.fullmatch(r"[\w./-]+", file)
                    or ".." in PurePosixPath(file).parts or str(PurePosixPath(file)) != file
                    or file in seen):
                raise ValueError(f"Invalid resource path: {file}")
            seen.add(file)
    return spec


def local(file: str) -> Path:
    path = ROOT / file
    if path.is_symlink() or path.resolve() != path:
        raise ValueError(f"Expected a regular resource path: {file}")
    return path


def create_pack(pack: dict) -> bytes:
    """Deterministic entry order, timestamps and permissions, no host paths."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        # Ship the notice with each redistributable pack. It is already in
        # the source tree and is never installed over the local license.
        for file in ["LICENSE", *sorted(pack["files"])]:
            data = local(file).read_bytes()
            if file != "LICENSE":
                pack["files"][file] = digest(data)
            info = zipfile.ZipInfo(file)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    data = buffer.getvalue()
    pack.update(digest(data))
    return data


def unpack(pack: dict, data: bytes) -> dict[str, bytes]:
    if digest(data) != {key: pack[key] for key in ("bytes", "sha256")}:
        raise ValueError(f"Archive size or SHA-256 mismatch: {pack['name']}")
    files = pack["files"]
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        if sorted(archive.namelist()) != sorted(["LICENSE", *files]):
            raise ValueError(f"Unexpected archive entries: {pack['name']}")
        if archive.read("LICENSE") != local("LICENSE").read_bytes():
            raise ValueError(f"Unexpected license: {pack['name']}")
        content = {}
        for file, expected in files.items():
            if archive.getinfo(file).file_size != expected["bytes"]:
                raise ValueError(f"Unexpected size: {file}")
            content[file] = archive.read(file)
            if digest(content[file]) != expected:
                raise ValueError(f"SHA-256 mismatch: {file}")
        return content


def pack_release(directory: Path, *, update=False) -> None:
    spec = load_lock()
    directory.mkdir(parents=True, exist_ok=True)
    for pack in spec["packs"].values():
        path = directory / pack["name"]
        if path.exists():
            raise FileExistsError(f"{path} exists, select a fresh destination")
    for group, pack in spec["packs"].items():
        previous_hash = pack.get("sha256")
        data = create_pack(pack)
        if not update and previous_hash != pack["sha256"]:
            raise ValueError(f"Rebuilt archive differs from the lock: {group}")
        unpack(pack, data)
        (directory / pack["name"]).write_bytes(data)
        print(f"{pack['name']}  {len(pack['files'])} files  {len(data):,} bytes")
    if update:
        LOCK.write_text(json.dumps(spec, indent=2) + "\n", encoding="utf-8", newline="\n")


def fetch(tag: str, pack: dict, directory: Path | None) -> bytes:
    name = pack["name"]
    if directory is not None:
        return (directory / name).read_bytes()
    url = f"{RELEASES}/{tag}/{name}"
    print(f"Downloading {url}", flush=True)
    for attempt in range(3):
        try:
            with urlopen(url, timeout=60) as response:
                return response.read(pack["bytes"] + 1)
        except OSError as exc:
            if attempt == 2:
                raise OSError(f"{url}: {exc}. You can also use --from-dir DIR.") from exc
            time.sleep(1 + attempt)


def ensure(groups=DEFAULT, *, check=False, directory=None, repair=False) -> None:
    spec = load_lock()
    for group in groups:
        pack = spec["packs"][group]
        missing = []
        for file, expected in pack["files"].items():
            path = local(file)
            if not path.exists():
                missing.append(file)
            elif digest(path.read_bytes()) != expected:
                if not repair:
                    raise ValueError(f"Modified resource: {file}. Back it up before using --repair.")
                missing.append(file)
        if missing:
            if check:
                raise ValueError(f"Missing {missing[0]}. Run python3 tools/resources.py --all")
            content = unpack(pack, fetch(spec["tag"], pack, directory))
            for file in missing:
                path = local(file)
                path.parent.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
                    staged = Path(tmp) / path.name
                    staged.write_bytes(content[file])
                    os.replace(staged, path)
        print(f"{group}: {len(pack['files'])} verified, {len(missing)} installed")


def main() -> None:
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--all", action="store_true", help="include regression test weights")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="verify offline, write nothing")
    mode.add_argument("--from-dir", type=Path, help="read release ZIPs from this directory offline")
    mode.add_argument("--pack", type=Path, help="rebuild all release ZIPs from local files")
    cli.add_argument("--repair", action="store_true", help="replace modified resources, too")
    cli.add_argument("--update-lock", action="store_true", help="pin new checksums when packaging")
    args = cli.parse_args()
    if args.update_lock and not args.pack:
        cli.error("--update-lock requires --pack")
    if args.pack:
        pack_release(args.pack, update=args.update_lock)
    else:
        ensure(ALL if args.all else DEFAULT, check=args.check, directory=args.from_dir, repair=args.repair)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        sys.exit(f"Resource error: {exc}")
