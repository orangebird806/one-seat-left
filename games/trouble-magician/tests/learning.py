"""Black-box checks for the public tutoring, privacy and playback contract."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import json
from math import isclose
import os
import socket
import subprocess
import tempfile
import time
from urllib.error import HTTPError

from binaries import binary
from mentor_analysis import verify as verify_analysis
import round4_rooms as live


def request(url, body=None, token=None, expect=200):
    try:
        result = live.api(url, body, token)
        assert expect == 200, (url, expect)
        return result
    except HTTPError as exc:
        with exc:
            assert exc.code == expect, (url, exc.code, expect, exc.read())
            assert json.load(exc)["error"]


def room(n=4, bots=3, human=True, learning=True, driver="builtin", status=200):
    h = request("/rooms", dict(name="Test classroom", player_name="Student", players=n,
                               ai_count=bots, participate=human, learning=learning,
                               ai_difficulties=["expert"]*bots, ai_driver=driver), expect=status)
    if h:
        return "/rooms/"+h["code"], h["token"]


def state(path, key):
    v = request(path+"/state", token=key)
    assert not set(v) & {"classroom", "cache", "actions", "initial", "lesson"}
    return v


def start(path, key, first=0):
    return request(path+"/start", dict(first=first, revision=state(path, key)["revision"]), key)


def control(path, key, old, mode, status=200):
    return request(path+"/playback", dict(revision=old["revision"], playback=mode), key, status)


def page(path, key, v):
    r = request(path+"/lesson", token=key)
    g = v["game"]
    l = r["lesson"]
    if g["viewer"] is None and l["analysis"]:
        assert all(not l["analysis"].get(key, {}).get("secret") for key in ("revisit", "repeat"))
    verify_analysis(g, l)
    assert set(r) == {"lesson", "revision"} and r["revision"] == v["revision"]
    assert l["seat"] == v["lesson_seat"] and l["sequence"] == g["sequence"]
    assert l["version"].startswith("expectimax-v")
    assert not set(l) & {"initial", "deck", "secret_pool", "seed", "cache", "agent", "actions", "rng"}
    assert l["alternatives"] >= 1 and len(l["hands"]) == min(l["alternatives"], 3)
    assert all(len(h["stones"]) == g["players"][l["seat"]]["hand_count"] for h in l["hands"])
    assert all(0 <= p <= 1+1e-8 for p in l["physical"]+l["probabilities"])
    assert isclose(sum(l["mean_deck"]), g["deck_count"], abs_tol=1e-7)
    assert isclose(sum(l["mean_hand"]), g["players"][l["seat"]]["hand_count"], abs_tol=1e-7)
    for i in range(1, 9):
        assert l["misses"][i] <= l["calls"][i]
        if l["unseen"][i] == 0 or l["draws_after_miss"][i] == 0:
            assert l["probabilities"][i] == 0
    if g["turn"] != l["seat"] or g["phase"] != "playing":
        assert not l["estimates"] and l["action"] is None
    else:
        assert l["action"] and (not g["legal_actions"] or l["action"] in g["legal_actions"])
    return l


def step(path, host, v):
    assert v["playback"] == "paused"
    armed = control(path, host, v, "step")
    assert armed["playback"] == "step"
    assert armed["game"]["sequence"] == v["game"]["sequence"]
    end = time.monotonic()+10
    while time.monotonic() < end:
        after = state(path, host)
        if after["playback"] == "paused":
            assert after["game"]["sequence"] == v["game"]["sequence"]+1
            assert after["revision"] == v["revision"]+2
            return after
        time.sleep(.025)
    raise AssertionError("Step did not finish")


@contextmanager
def playing_ai():
    with subprocess.Popen([binary("magician-ai")], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as child:
        def send(**cmd):
            print(json.dumps(cmd), file=child.stdin, flush=True)
            answer = json.loads(child.stdout.readline())
            assert "error" not in answer, answer
            return answer
        try:
            yield send
        finally:
            child.stdin.close()
            child.wait(timeout=10)


def recap_entry(g, lesson, action):
    """Independent reconstruction from the lesson taken before acting."""
    def choice(move):
        spell = move.get("spell")
        value = next((x["value"] for x in lesson["estimates"] if x["action"] == move), None)
        return {"action": move, "hit": lesson["probabilities"][spell] if spell else None, "value": value}
    p = g["players"][g["turn"]]
    return dict(number=g["sequence"]+1, round=g["round"], hp=p["hp"], score=p["score"],
                hand_count=p["hand_count"], can_stop={"type": "stop"} in g["legal_actions"],
                played=choice(action), advice=choice(lesson["action"]))


def human_play(path, key, v):
    """Compare the teacher to an independent AI receiving only the human seat's views."""
    assert v["game"]["viewer"] == 0 and v["playback"] == "auto"
    control(path, key, v, "step", 400)
    paused = control(path, key, v, "paused")
    control(path, key, v, "paused", 409)
    control(path, key, paused, "step", 400)
    v = paused
    assert v["review_sequence"] is None
    request(path+"/review", token=key, expect=400)
    request(path+"/recap", token=key, expect=400)
    recap = []
    previous = None
    with playing_ai() as send:
        assert send(op="reset", version=v["seats"][1]["ai_version"], seed=122)["ok"]
        for _ in range(24):
            g = v["game"]
            if g["phase"] in ("finished", "round_end"):
                break
            assert g["players"][0]["hand"] is None and v["lesson_seat"] == 0
            assert all(p["hand"] and p["secrets"] is None for p in g["players"][1:]) or g["phase"] == "choose_secret"
            send(op="observe", observation=g)
            lesson = page(path, key, v)
            if g["turn"] == 0:
                decision = send(op="decide", observation=g)
                if g["phase"] == "playing":
                    assert lesson["action"] == decision["action"]
                    assert lesson["probabilities"] == decision["probabilities"]
                    assert sorted(lesson["estimates"], key=str) == sorted(decision["estimates"], key=str)
                else:
                    assert lesson["reason"] == "secret"
                v = request(path+"/actions", dict(revision=v["revision"], action=decision["action"]), key)
                prior = request(path+"/review", token=key)
                if g["phase"] == "playing":
                    assert v["review_sequence"] == g["sequence"]+1
                    assert prior["game"] == dict(g, events=[])
                    assert prior["lesson"] == lesson
                    assert prior["action"] == decision["action"]
                    previous = prior
                    recap.append(recap_entry(g, lesson, decision["action"]))
                else:
                    assert prior == dict(previous, revision=v["revision"])
                assert v == state(path, key)
            else:
                assert lesson["reason"] == "observing"
                v = step(path, key, v)
        assert previous is not None
        assert request(path+"/recap", token=key) == dict(revision=v["revision"], seat=0, entries=recap)
        assert request(path+"/review", token=key) == dict(previous, revision=v["revision"])
    return v


def earlier_decisions(path, user, bot):
    """An external seat acts only under test control, so no races or hidden peeks."""
    request(path+"/recap", token=bot, expect=403)
    request(path+"/recap", expect=401)
    request(path+"/review/1", token=bot, expect=403)
    request(path+"/observations/1", token=bot, expect=403)
    request(path+"/observations/1", expect=401)
    request(path+"/review/1", expect=401)
    exports = {}
    snapshots = {}
    skipped = []
    first_pass = None
    for _ in range(96):
        room = state(path, user)
        g = room["game"]
        seq = g["sequence"]+1
        if g["phase"] == "round_end":
            move, caller = {"type": "next_round"}, user
            skipped.append(seq)
        else:
            caller = (user, bot)[g["turn"]]
            # Cast a potion, stop on success. No damage to the opponent,
            # no secrets, and after eight hits the round must run out.
            move = {"type": "stop"} if g["minimum"] == 8 else {"type": "cast", "spell": 8}
            if caller == user:
                snapshots[seq] = (g, page(path, user, room), move)
                exports[seq] = request(f"{path}/observations/{seq}?seat=1", token=user)
            else:
                skipped.append(seq)
        request(path+"/actions", dict(revision=room["revision"], action=move), caller)
        if first_pass is None and caller == user:
            first_pass = request(path+"/recap", token=user)
        if g["round"] == 2 and caller == user:
            break
    assert len(snapshots) > 1 and g["round"] == 2
    room = state(path, user)
    last = request(path+"/review", token=user)
    assert last["decisions"] == list(snapshots)
    recap = request(path+"/recap?seat=1", token=user)
    assert recap == dict(revision=room["revision"], seat=0,
                         entries=[recap_entry(*x) for x in snapshots.values()])
    assert recap["entries"][:1] == first_pass["entries"]
    assert all(e["number"] not in skipped for e in recap["entries"])
    assert room["review_sequence"] == max(snapshots)
    current = page(path, user, room)
    for k in [0, -1, "a", "18446744073709551616", seq+1, *skipped]:
        request(f"{path}/review/{k}", token=user, expect=400)
        # The current unplayed decision can be exported as well.
        if k != seq+1 or room["game"]["turn"] != 0:
            request(f"{path}/observations/{k}", token=user, expect=400)
    for k, (view, lesson, move) in reversed(snapshots.items()):
        item = request(f"{path}/review/{k}?seat=1", token=user)
        assert item["game"] == dict(view, events=[])
        history = request(f"{path}/observations/{k}", token=user)
        assert history == exports[k] and len(history) == k
        assert history[-1] == dict(view, events=item["trail"])
        for i, o in enumerate(history):
            assert set(o) == set(view) and o["viewer"] == 0 and o["sequence"] == i
            assert o["players"][0]["hand"] is None and o["players"][1]["secrets"] is None
            assert not ({"seed", "deck", "secret_pool", "rng", "name", "token", "code"} & o.keys())
            assert i == k-1 or not o["events"]
        if tool := os.getenv("MAGICIAN_LESSON_VIEW"):
            result = subprocess.check_output([tool], input=(json.dumps(history)+"\n").encode())
            assert json.loads(result) == lesson
        assert item["action"] == move and item["lesson"] == lesson
        assert item["decisions"] == list(snapshots)
        assert item["trail"] == [e for e in view["events"]
                                 if e["round"] == view["round"] and e["kind"] != "round_start"]
        assert item["game"]["players"][0]["hand"] is None
        assert item["game"]["players"][1]["secrets"] is None
        assert set(item) == {"decisions", "game", "trail", "action", "revision", "lesson"}
        if k == max(snapshots):
            assert item == last
    assert state(path, user) == room and page(path, user, room) == current
    assert request(path+"/review", token=user) == last
    return path, user, min(snapshots), item, recap


def test():
    # Open seats count as humans as well, even if the host is not seated.
    room(4, 2, False, status=400)
    room(4, 2, True, status=400)
    normal, key = room(learning=False)
    v = start(normal, key)
    assert not v["learning"] and v["lesson_seat"] is None and v["playback"] is None
    request(normal+"/lesson", token=key, expect=403)
    request(normal+"/review", token=key, expect=403)
    request(normal+"/recap", token=key, expect=403)
    request(normal+"/review/1", token=key, expect=403)
    request(normal+"/observations/1", token=key, expect=403)
    control(normal, key, v, "paused", 400)

    guest, owner = room(3, 2, False)
    member = request(guest+"/join", dict(name="Only student"))["token"]
    request(guest+"/join", dict(name="Second student"), expect=400)
    assert start(guest, owner, 2)["lesson_seat"] is None
    student = state(guest, member)
    assert student["lesson_seat"] == 2
    request(guest+"/lesson", token=owner, expect=403)
    control(guest, member, student, "paused", 403)
    assert page(guest, member, student)["seat"] == 2
    paused = control(guest, owner, state(guest, owner), "paused")
    before = state(guest, member)
    move = {"type": "cast", "spell": 1}
    after = request(guest+"/actions", dict(revision=before["revision"], action=move), member)
    assert after["review_sequence"] == 1 and state(guest, owner)["review_sequence"] is None
    request(guest+"/review", expect=401)
    request(guest+"/review", token=owner, expect=403)
    request(guest+"/recap", token=owner, expect=403)
    request(guest+"/review/1", token=owner, expect=403)
    request(guest+"/observations/1", token=owner, expect=403)
    reviewed = request(guest+"/review?seat=0&sequence=999", token=member)
    assert reviewed["game"] == dict(before["game"], events=[])
    assert reviewed["action"] == move and reviewed["lesson"]["seat"] == 2
    assert reviewed["game"]["players"][2]["hand"] is None
    verify_analysis(reviewed["game"], reviewed["lesson"])
    assert request(guest+"/recap?seat=0", token=member) == dict(
        revision=after["revision"], seat=2, entries=[recap_entry(before["game"], reviewed["lesson"], move)])

    ext, user = room(2, 1, True, driver="external")
    bot = request(ext+"/agents", token=user)["agents"][0]["token"]
    request(ext+"/ready", dict(difficulty="expert"), bot)
    ev = start(ext, user, 1)
    assert ev["lesson_seat"] == 0
    assert state(ext, bot)["lesson_seat"] is None
    request(ext+"/lesson", token=bot, expect=403)
    request(ext+"/review", token=bot, expect=403)
    assert page(ext, user, ev)["action"] is None
    old_review = earlier_decisions(ext, user, bot)

    for n in range(2, 6):
        p, h = room(n, n-1)
        assert request(p+"/agents", token=h) == {"agents": []}
        request(p+"/lesson", token=h, expect=400)
        request(p+"/lesson", expect=401)
        request(p+"/lesson", token=owner, expect=401)
        v = start(p, h)
        l = page(p, h, v)
        assert request(p+"/lesson?seat=1", token=h)["lesson"] == l
        assert l["version"] == v["seats"][1]["ai_version"]
        if n == 4:
            human_play(p, h, v)

    path, host = room(4, 4, False)
    v = start(path, host, 3)
    assert v["playback"] == "paused" and v["lesson_seat"] == 3
    assert v["review_sequence"] is None
    request(path+"/review", token=host, expect=403)
    request(path+"/recap", token=host, expect=403)
    request(path+"/review/1", token=host, expect=403)
    request(path+"/observations/1", token=host, expect=403)
    assert all(p["hand"] and p["secrets"] is None for p in v["game"]["players"])
    with ThreadPoolExecutor(max_workers=6) as pool:
        copies = list(pool.map(lambda _: page(path, host, v), range(8)))
        assert all(c == copies[0] for c in copies)
    for i in range(160):
        if v["game"]["phase"] == "round_end":
            request(path+"/lesson", token=host, expect=400)
            v = step(path, host, v)
            assert v["game"]["round"] == 2
            break
        l = page(path, host, v)
        assert l["seat"] == v["game"]["turn"]
        v = step(path, host, v)
        if l["action"] is not None:
            assert v["game"]["last_transition"]["action"] == l["action"]
    else:
        raise AssertionError("Game did not advance to next round")
    v = step(path, host, v)
    if v["game"]["phase"] == "round_end":
        v = step(path, host, v)
    assert v["game"]["round"] >= 2
    return path, host, v, page(path, host, v), (guest, member, reviewed), old_review


def run():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        live.port = s.getsockname()[1]
    live.url = f"http://127.0.0.1:{live.port}"
    with tempfile.TemporaryDirectory() as directory:
        with live.launch(binary("magician-server"), directory):
            path, host, v, l, (other, member, prior), (old, user, number, snap, recap) = test()
        with live.launch(binary("magician-server"), directory):
            assert request(other+"/review", token=member) == prior
            assert request(f"{old}/review/{number}", token=user) == snap
            assert request(old+"/recap", token=user) == recap
            assert state(path, host) == v and page(path, host, v) == l
            time.sleep(2.9)
            assert state(path, host) == v
            resumed = control(path, host, v, "auto")
            assert resumed["playback"] == "auto"
            end = time.monotonic()+8
            while time.monotonic() < end:
                newer = state(path, host)
                if newer["game"]["sequence"] > v["game"]["sequence"]:
                    break
                time.sleep(.1)
            else:
                raise AssertionError("Automatic play did not resume")
            pause = control(path, host, newer, "paused")
            time.sleep(3)
            assert state(path, host) == pause
    print("Verified classroom seats, permissions, advice, pre-move review, recap, stepped moves, rounds and restart.")


if __name__ == "__main__":
    run()
