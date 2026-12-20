"""Exercise live aliases, observation privacy and restart compatibility in an isolated store."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.request

from binaries import ROOT, EXT, binary, clean_env, seat_versions


def api(path, body=None, token=None):
    req = urllib.request.Request(url + "/api" + path, None if body is None else json.dumps(body).encode(),
                                 {"Content-Type": "application/json"})
    if token:
        req.add_header("Authorization", "Bearer " + token)
    with urllib.request.urlopen(req, timeout=10) as response:
        state = json.load(response)
    if isinstance(state, dict) and "game" in state:
        text = json.dumps(state)
        for key in ("pending", "agent", "network", "hypotheses", "styles", "insight",
                    "weights", "by_hand", "deck", "rng", "secret_pool"):
            assert '"' + key + '":' not in text, key
    return state


@contextmanager
def launch(exe, path, *, root=ROOT, prefix=()):
    env = clean_env(WEB_DIR="web/dist", DATA_DIR=path,
                    BIND_ADDR=f"127.0.0.1:{port}")
    with subprocess.Popen([*prefix, exe], cwd=root, env=env, stdout=subprocess.DEVNULL) as server:
        try:
            for _ in range(200):
                assert server.poll() is None
                try:
                    api("/health")
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise RuntimeError("HTTP server did not start")
            yield
        finally:
            server.terminate()
            server.wait(timeout=15)


def create(policies, participate=False):
    handle = api("/rooms", dict(name="Round 4 test", player_name="Guest",
                                players=len(policies)+int(participate), participate=participate,
                                ai_count=len(policies), ai_difficulties=policies, ai_driver="builtin"))
    path, key = "/rooms/"+handle["code"], handle["token"]
    state = api(path+"/state", token=key)
    started = api(path+"/start", dict(first=1 if participate else 0, revision=state["revision"]), key)
    return path, key, started


def verify(path, key, lineup, minimum, human=False):
    state = api(path+"/state", token=key)
    assert [s["ai_version"] for s in state["seats"] if s["kind"] == "ai"] == lineup
    game = state["game"]
    if game["phase"] in ("playing", "choose_secret"):
        if human:
            assert game["viewer"] == 0
            assert game["players"][0]["hand"] is None
            assert game["players"][0]["secrets"] is not None
        else:
            assert game["viewer"] is None and game["legal_actions"] == []
        for p in game["players"][int(human):]:
            assert p["secrets"] is None and p["hand"] is not None
    return game["sequence"] >= minimum


def wait_moves(rooms, steps):
    end = time.monotonic() + 65
    while time.monotonic() < end:
        checks = [verify(p, token, versions, steps if not user else 1, user)
                  for p, token, versions, user in rooms]
        if all(checks):
            return
        time.sleep(.25)
    raise AssertionError(f"Game stalled with {checks}")


if __name__ == "__main__":
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    versions_by_n = seat_versions()
    old = os.environ.get("MAGICIAN_BASELINE_DIR")
    with tempfile.TemporaryDirectory() as path:
        rooms = []
        if old:
            with launch(Path(old) / ("magician-server" + EXT), path):
                p, token, _ = create(["expert", "hard", "normal", "easy"])
                legacy = ["residual-nn-v1/nn-ppo-v8-144", "planner-v3", "tactician-v1", "apprentice-v1"]
                rooms.append((p, token, legacy, False))
                wait_moves(rooms, 1)
        with launch(binary("magician-server"), path):
            for n in range(2, 6):
                versions = versions_by_n[str(n)]
                for j in range(2 if n < 4 else 1):
                    names = (["expert", "normal", "hard", "easy", "expert"] if j == 0
                             else ["hard", "easy", "expert"])[:n]
                    p, token, state = create(names)
                    expected = [versions[k] for k in names]
                    assert [s["ai_version"] for s in state["seats"]] == expected
                    rooms.append((p, token, expected, False))
            p, token, _ = create(["expert", "expert", "expert"], True)
            rooms.append((p, token, ["expectimax-v4"]*3, True))
            wait_moves(rooms, 2)
        with launch(binary("magician-server"), path):
            wait_moves(rooms, 6)
    print("Verified concrete 2–5 seat AI versions, participant and spectator privacy, and room restart")
    if old:
        print("Verified a game created by the previous release retained its four pinned policies")
