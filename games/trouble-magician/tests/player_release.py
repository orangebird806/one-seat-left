"""Smoke-test a freshly built portable release in an isolated empty directory.

Only run trusted, locally built archives. For a Windows cross-build, --runner
can specify a local Wine wrapper. This test doesn't run the GUI launcher.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import socket
import tarfile
import tempfile
import urllib.request
import zipfile

from binaries import ROOT, promoted
from dragon_replay import replay
from promoted_models import cli, read
import round4_rooms as rooms


def extract_runtime(path, dest):
    checksum = Path(str(path)+".sha256")
    if checksum.exists():
        expected, name = checksum.read_text(encoding="ascii").split()
    else:
        sums = path.with_name("SHA256SUMS.txt").read_text(encoding="ascii")
        (expected, name), = (s.split() for s in sums.splitlines() if s.endswith("  " + path.name))
    assert name == path.name and hashlib.sha256(path.read_bytes()).hexdigest() == expected
    if path.name.endswith(".tar.gz"):
        with tarfile.open(path, "r:gz") as archive:
            assert all(item.isfile() for item in archive)
            archive.extractall(dest, filter="data")
    else:
        with zipfile.ZipFile(path) as archive:
            assert archive.testzip() is None
            archive.extractall(dest)
    root, = dest.iterdir()
    files = {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
             for p in root.rglob("*") if p.is_file() and p.name != "CHECKSUMS.json"}
    assert files == read(root/"CHECKSUMS.json")
    assert [x for x in files if x.startswith("data/")] == ["data/README.txt"]
    return root


def unpack(path, dest):
    root = extract_runtime(path, dest)
    assert (root/"docs/AI-ROUND4.html").read_bytes() == (ROOT/"docs/AI-ROUND4.html").read_bytes()
    for ref in re.findall(r"\]\(([^)]+)\)", (root/"docs/AI-ROUND4.md").read_text(encoding="utf-8")):
        if not ref.startswith(("https://", "http://", "#")):
            assert (root/"docs"/ref.split("#")[0]).is_file(), ref
    assert read(root/"bots/promotion.json") == promoted()
    return root


def check_server(root, info, prefix):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        rooms.port = s.getsockname()[1]
    rooms.url = f"http://127.0.0.1:{rooms.port}"
    lineups = promoted()["lineups"]
    assert info["builtin_ai"] == read(root/"bots/bots.json")["builtin"]
    windows = info["platform"] == "windows-x86_64"
    entry = info["server"] if windows else info["entrypoint"]
    active = []
    for expected in (1, 2):
        with rooms.launch(root/entry, "data", root=root, prefix=prefix):
            if not active:
                with urllib.request.urlopen(rooms.url+"/", timeout=5) as home:
                    assert home.read() == (root/"web/dist/index.html").read_bytes()
                for n in range(2, 6):
                    names = ["expert", "normal", "hard", "easy", "expert"][:n]
                    path, token, _ = rooms.create(names)
                    active.append((path, token, [lineups[str(n)][name] for name in names], False))
            rooms.wait_moves(active, expected)
    assert len(list((root/"data").glob("*.json"))) == 4


def check(path, prefix):
    with tempfile.TemporaryDirectory(prefix="magician-portable-") as tmp:
        root = unpack(path, Path(tmp))
        info = read(root/"VERSION.json")
        assert info["name"] == root.name
        assert (root/info["entrypoint"]).is_file() and (root/info["local_only_entrypoint"]).is_file()
        commands = {"magician-simulator": info["simulator"], "magician-ai": info["bots"]}

        def client(name):
            return cli(name, command=[*prefix, root/commands[name]], cwd=root)

        replay(read("reports/ai/round4/dragon-example.json"), client)
        check_server(root, info, prefix)
    print("Verified files, replay, web app, 2–5 player AI rooms and restart in", path.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--runner", type=Path)
    args = parser.parse_args()
    check(args.archive, [args.runner.resolve()] if args.runner else [])
