"""End-to-end checks for completed-game archives using an isolated server."""
from pathlib import Path
import copy
import json
import socket
import tempfile
from urllib.error import HTTPError

from binaries import binary
import round4_rooms as server


def request(path, body=None, token=None, status=200):
    try:
        value = server.api(path, body, token)
    except HTTPError as exc:
        with exc:
            assert exc.code == status, (path, exc.code, status)
            assert json.load(exc)["error"]
            return
    assert status == 200, (path, status)
    return value


def new_game(players, bots, learning):
    owner = request("/rooms", dict(name="private-room-name", player_name="private-player-name",
                                    participate=True, players=players, learning=learning,
                                    ai_count=bots, ai_driver="external",
                                    ai_difficulties=["expert"]*bots))
    path = "/rooms/" + owner["code"]
    key = owner["token"]
    request(path + "/replay", token=key, status=400)
    tokens = [key]
    for ai in request(path + "/agents", token=key)["agents"]:
        tokens.append(ai["token"])
        request(path + "/ready", dict(difficulty="expert"), ai["token"])
    while len(tokens) < players:
        tokens.append(request(path + "/join", dict(name="private-guest"))["token"])
    revision = request(path + "/state", token=key)["revision"]
    state = request(path + "/start", dict(first=players-1, revision=revision), key)
    assert not state["replay_available"]
    assert "recording" not in state
    if not learning:
        request(path + "/review", token=key, status=403)
        request(path + "/recap", token=key, status=403)
    request(path + "/replay", status=401)
    request(path + "/replay", token=key, status=400)
    request(path + "/actions", dict(action=dict(type="stop"), revision=revision), key, 409)
    return path, tokens


def play(path, tokens, steps=None):
    """Human, guest and external seats all go through the public action API."""
    view = request(path+"/state", token=tokens[0])
    history = []
    checked_end = False
    while view["game"]["phase"] != "finished":
        g = view["game"]
        assert "recording" not in view and not view["replay_available"]
        assert "seed" not in g and "rng" not in g
        if g["phase"] == "round_end":
            if not checked_end:
                request(path + "/replay", token=tokens[0], status=400)
                checked_end = True
            actor, move = 0, dict(type="next_round")
        elif g["phase"] == "choose_secret":
            actor, move = g["turn"], dict(type="take_secret", index=g["secret_slots"][-1])
        else:
            actor = g["turn"]
            # The same guess can miss, hit, or lead to a secret and a stop.
            if g["minimum"] > 1:
                move = dict(type="stop")
            else:
                move = dict(type="cast", spell=4 if g["round"] == 1 else 8)
        history.append([actor, move])
        view = request(path+"/actions", dict(revision=view["revision"], action=move), tokens[actor])
        assert len(history) < 2048
        if steps and len(history) == steps:
            return history
    return history


def check(path, tokens, bots, history, learning):
    state = request(path+"/state", token=tokens[0])
    assert state["game"]["phase"] == "finished" and state["replay_available"]
    archive = request(path+"/replay", token=tokens[0])
    assert archive["format"] == "trouble-magician-replay-v1"
    assert archive["actions"] == history
    assert isinstance(archive["seed"], str) and 0 <= int(archive["seed"]) < 2**64
    assert archive["scores"] == [p["score"] for p in state["game"]["players"]]
    assert archive["winners"] == state["game"]["winners"]
    raw = json.dumps(archive)
    for text in tokens + ["token", "agent", "pending", "private-", "network", "secret_pool",
                          "host", "name", "created", "recording", "uncertain_secrets"]:
        assert text not in raw, text
    for s in range(1, len(tokens)):
        if s <= bots:
            request(path+"/replay", token=tokens[s], status=403)
        else:
            assert request(path+"/replay", token=tokens[s]) == dict(archive, focus=s)

    def page(which="table", seat=0, number=None, replay=archive, status=200):
        return request("/replays", dict(replay=replay, page=which, seat=seat,
                                         number=number), status=status)

    for seat in range(len(tokens)):
        result = page(seat=seat)
        frames = result["frames"]
        assert len(frames) == len(history)+1 == len(result["hands"])
        assert frames[0]["turn"] == archive["first"] and frames[-1]["phase"] == "finished"
        for n, f in enumerate(frames):
            assert f["sequence"] == n and f["viewer"] == seat
            me = f["players"][seat]
            assert me["hand"] is None and len(result["hands"][n]) == me["hand_count"]
            assert all(p["secrets"] is None for i,p in enumerate(f["players"]) if i != seat)
            if not n:
                continue
            t = f["last_transition"]
            assert history[n-1] == [t["player"], t["action"]]
            if t["action"]["type"] == "cast":
                e = f["events"][0]
                assert e["kind"] == ("cast" if t["success"] else "miscast")
                if (f["result"] or {}).get("reason") != "empty_hand":
                    assert e["hp_changes"] == [
                        b["hp"]-a["hp"] for a,b in zip(frames[n-1]["players"],f["players"])]
        numbers = [i+1 for i,(p,a) in enumerate(history)
                   if p == seat and a["type"] in ("cast","stop")]
        if not numbers:
            continue
        report = page("recap",seat)
        assert [e["number"] for e in report["entries"]] == numbers
        for number in (numbers[0], numbers[-1]):
            review = page("review",seat,number)
            assert review["decisions"] == numbers
            assert review["action"] == history[number-1][1]
            assert review["game"] == dict(frames[number-1], events=[])
            assert review["lesson"]["sequence"] == number-1
            assert review["lesson"]["seat"] == seat
            if seat == 0 and learning:
                live = request(path+"/review/"+str(number),token=tokens[0])
                assert live == dict(review,revision=state["revision"])
        page("review",seat,0,status=400)
    page("table",len(tokens),status=400)
    for update in (dict(actions=history[:-1]), dict(actions=history+history[:1]),
                   dict(seed="1e99"),dict(ruleset="future"),dict(format="bad"),
                   dict(first=99),dict(focus=99),dict(uncertain_secrets=[0]),
                   dict(winners=[]),dict(scores=[]),dict(actions=history[:1]*2049)):
        page(replay=dict(archive,**update),status=400)
    other = copy.deepcopy(archive)
    other["actions"][0][1] = dict(type="take_secret", index=9999999)
    page(replay=other,status=400)
    request("/replays", dict(replay=dict(archive,token="unknown"),page="table"),status=422)
    request("/replays", dict(replay=archive,page="table",extra="x"*262144),status=413)
    assert request(path+"/state", token=tokens[0]) == state
    return archive


def run():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        server.port = sock.getsockname()[1]
    server.url = f"http://127.0.0.1:{server.port}"
    exe = binary("magician-server")
    with tempfile.TemporaryDirectory() as directory:
        with server.launch(exe, directory):
            path, tokens = new_game(5, 0, False)
            earlier = play(path, tokens, steps=8)
        with server.launch(exe, directory):
            archive = check(path,tokens,0,earlier+play(path,tokens),False)
            assert len(archive["actions"]) > 100
            for n, bots, learning in [(2,0,False),(3,2,True),(4,3,False)]:
                code, keys = new_game(n,bots,learning)
                check(code,keys,bots,play(code,keys),learning)
        with server.launch(exe, directory):
            assert request(path+"/replay",token=tokens[0]) == archive
        # A legacy room is still playable, but a truncated display log cannot
        # be passed off as a complete replay.
        snapshot = Path(directory)/(path.split("/")[-1]+".json")
        old = json.loads(snapshot.read_text())
        del old["recording"]
        snapshot.write_text(json.dumps(old))
        with server.launch(exe, directory):
            assert not request(path+"/state",token=tokens[0])["replay_available"]
            request(path+"/replay",token=tokens[0],status=400)
    with tempfile.TemporaryDirectory() as empty, server.launch(exe, empty):
        frames = request("/replays",dict(replay=archive,page="table"))["frames"]
        assert frames[-1]["winners"] == archive["winners"]
        assert not list(Path(empty).iterdir())
    print("Verified 2–5 seats, full transitions, privacy, classroom parity, invalid files and restart.")


if __name__ == "__main__":
    run()
