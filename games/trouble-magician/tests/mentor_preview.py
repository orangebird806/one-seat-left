"""Smoke-test a trusted, locally built portable player or classroom archive after extraction.

Linux runs the actual shell launcher. Windows uses the packaged server
directly, with --runner pointing at Wine for a cross-test. Both variants
exercise the embedded AI. The tools bundle also tests its CLI programs.
"""
from contextlib import ExitStack
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import tempfile
import urllib.request

import learning
from binaries import ROOT, seat_versions
from player_release import extract_runtime
from promoted_models import cli, read
import round4_rooms as rooms


def verify_files(root, info):
    assert info["name"] == root.name and info["release_kind"].endswith(("-player", "-mentor-play", "-mentor-preview"))
    if info["release_kind"].endswith("-player"):
        spec = read("resources.lock.json")
        assert info["tag"] == "v" + info["version"]
        assert info["version"] == read("web/package.json")["version"]
        assert info["resources_sha256"] == hashlib.sha256((ROOT/"resources.lock.json").read_bytes()).hexdigest()
        assert info["name"] == f"trouble-magician-{info['tag']}-{info['platform']}"
        assets = root/"web/dist/assets"
        expected = sorted(row["sha256"] for row in spec["packs"]["art"]["files"].values())
        assert sorted(hashlib.sha256(p.read_bytes()).hexdigest() for p in assets.glob("*.webp")) == expected
    files = read(root/"CHECKSUMS.json")
    assert info["license"] == "MIT" and info["copyright"] == "© 2026 orangebird"
    assert "LICENSE" in files and (root/"LICENSE").read_bytes() == (ROOT/"LICENSE").read_bytes()
    assert "THIRD_PARTY_NOTICES.txt" in files
    notices = (root/"THIRD_PARTY_NOTICES.txt").read_text(encoding="utf-8-sig")
    assert "Vite " in notices and "tokio 1." in notices and "serde 1." in notices
    for field in ("server", "entrypoint", "local_only_entrypoint"):
        assert info[field] in files
    assert info["builtin_ai"] == read("packaging/bots.json")["builtin"]
    docs = ["API", "RULES", "MENTOR"]
    if info["release_kind"].endswith("-mentor-preview"):
        assert info["bots"] in files and info["simulator"] in files
        assert info["builtin_ai"] == read(root/"bots/bots.json")["builtin"]
        assert read(root/"bots/levels.json") == read("models/round4/levels.json")
        docs.append("SIMULATOR")
    else:
        assert "bots" not in info and "simulator" not in info
        assert not (root/"bots").exists() and "docs/SIMULATOR.md" not in files
        assert not any("magician-ai" in f or "magician-simulator" in f for f in files)
        assert "magician-ai" not in (root/"玩法说明.txt").read_text(encoding="utf-8-sig")
    assert not any("promotion.json" in p or p.endswith(".map") for p in files)
    for doc in docs:
        path = root/f"docs/{doc}.md"
        assert path.read_bytes() == (ROOT/f"docs/{doc}.md").read_bytes()
        for link in re.findall(r"\]\(([^)]+)\)", path.read_text(encoding="utf-8")):
            if not link.startswith(("#", "https://", "http://")):
                assert (path.parent/link.split("#")[0]).is_file(), (path, link)
    if info["platform"].startswith("windows"):
        for key, mode in (("entrypoint", "lan"), ("local_only_entrypoint", "local")):
            target = root/info[key]
            text = target.read_text(encoding="utf-8")
            assert "launcher.ps1" in text and "-Mode "+mode in text
        assert (root/"launcher.ps1").read_bytes().startswith(b"\xef\xbb\xbf")
    else:
        assert os.access(root/info["entrypoint"], os.X_OK)


def verify_cli(root, info, prefix, versions):
    with ExitStack() as stack:
        sim, bot = (stack.enter_context(cli(name, command=[*prefix, root/info[name]], cwd=root))
                    for name in ("simulator", "bots"))
        for n, labels in versions.items():
            sim(op="reset", players=int(n), seed=10034+int(n))
            view = sim(op="observe", seat=0)
            assert view["players"][0]["hand"] is None
            for label, version in labels.items():
                decisions = []
                for sel in (label, version):
                    bot(op="reset", version=sel, seed=343)
                    d = bot(op="decide", observation=view)
                    d.pop("elapsed_ms")
                    assert d["version"] == version and d["action"] in view["legal_actions"]
                    decisions.append(d)
                assert decisions[0] == decisions[1]


def verify_web(root):
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    assets = root/"web/dist/assets"
    for answer in (ROOT/"web/src/answers").glob("*.json"):
        assert len(list(assets.glob(answer.stem+"-*.js"))) == 1, answer
    sources = "\n".join(p.read_text(encoding="utf-8") for p in (root/"web/dist").rglob("*")
                        if p.suffix in (".js", ".css", ".html"))
    assert all(p.name in sources for p in assets.iterdir()), "Unreferenced asset in archive"
    assert not (root/"web/dist/.vite").exists()
    for path in sorted((root/"web/dist").rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(root/"web/dist").as_posix()
        url = rooms.url+"/"+("" if relative == "index.html" else relative)
        with opener.open(url, timeout=10) as r:
            assert r.read() == path.read_bytes(), url


def verify_builtin(versions):
    # Exercise each difficulty as first player with no external program.
    for n, lineup in versions.items():
        for difficulty, version in lineup.items():
            room = rooms.api("/rooms", dict(name="难度检查", player_name="旁观",
                             players=int(n), ai_count=int(n), participate=False, learning=True,
                             ai_difficulties=[difficulty]*int(n), ai_driver="builtin"))
            path, key = "/rooms/"+room["code"], room["token"]
            v = learning.start(path, key)
            assert all(s["ai_version"] == version for s in v["seats"])
            learning.step(path, key, v)


def verify_server(root, info, prefix, versions):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        rooms.port = s.getsockname()[1]
    rooms.url = f"http://127.0.0.1:{rooms.port}"
    entry = info["server"] if info["platform"].startswith("windows") else info["entrypoint"]
    games = []
    with rooms.launch(root/entry, "data", root=root, prefix=prefix):
        if "version" in info:
            assert rooms.api("/health")["version"] == info["version"]
        verify_web(root)
        for n in range(2, 6):
            names = ["expert", "normal", "hard", "easy"][:n-1]
            info = rooms.api("/rooms", dict(name="夜校", player_name="学员", players=n, ai_count=n-1,
                         participate=True, learning=True, ai_difficulties=names, ai_driver="builtin"))
            path, key = "/rooms/"+info["code"], info["token"]
            v = learning.start(path, key)
            v = learning.control(path, key, v, "paused")
            assert [s["ai_version"] for s in v["seats"][1:]] == [versions[str(n)][j] for j in names]
            lesson = learning.page(path, key, v)
            saved = learning.request(path+"/actions", dict(revision=v["revision"], action=lesson["action"]), key)
            games.append((path, key, saved, lesson))
        # All built-ins in a lesson start paused. Check both acting and
        # non-acting views, never using a real room or real player token.
        path, key = learning.room(4, 4, False)
        v = learning.start(path, key)
        assert v["playback"] == "paused" and v["lesson_seat"] == 0
        learning.page(path, key, v)
        demo = path, key, v
    with rooms.launch(root/entry, "data", root=root, prefix=prefix):
        for path, key, previous, lesson in games:
            assert learning.state(path, key) == previous
            result = learning.request(path+"/review/1", token=key)
            assert result["lesson"] == lesson and result["action"] == lesson["action"]
            views = learning.request(path+"/observations/1", token=key)
            assert len(views) == 1 and views[0]["players"][0]["hand"] is None
        path, key, v = demo
        assert learning.state(path, key) == v
        moved = learning.step(path, key, v)
        assert moved["playback"] == "paused" and moved["game"]["sequence"] == 1
        assert len(list((root/"data").glob("*.json"))) == 5
        verify_builtin(versions)


def check(path, prefix):
    versions = seat_versions()
    with tempfile.TemporaryDirectory(prefix="星塔 便携包 ") as tmp:
        root = extract_runtime(path, Path(tmp))
        info = read(root/"VERSION.json")
        verify_files(root, info)
        if "bots" in info:
            verify_cli(root, info, prefix, versions)
        verify_server(root, info, prefix, versions)
    print("Verified clean portable files, web assets, 16 built-in AI combinations, lessons, review, export, stepping and restart in", path.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--runner", type=Path)
    args = parser.parse_args()
    check(args.archive, [args.runner.resolve()] if args.runner else [])
