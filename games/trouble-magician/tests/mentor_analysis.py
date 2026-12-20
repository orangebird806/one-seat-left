"""Cross-check the tutor's derived statements against a real participant view.

Run after the Rust example, or import verify from the black-box server test:
  cargo run --release --example lesson_cases -p magician-ai -- 18 | python3 tests/mentor_analysis.py
"""
import itertools
import json
import math
from pathlib import Path
import struct
import sys
from collections import Counter


def close(a, b, eps=1e-7):
    assert math.isfinite(a) and math.isfinite(b) and abs(a-b) < eps, (a, b)


def action_id(action):
    return action.get("spell", 0)


def immediate(g, spell, branch):
    """Public changes before the next cast, or payoffs if this cast ends the round."""
    if not spell:
        assert branch["payout"] is None and branch["hit"] is None
        return
    me, players = g["turn"], g["players"]
    hp = [p["hp"] for p in players]
    secrets = [p["secret_count"] for p in players]
    die = branch["die"] or 1
    hit = branch["hit"]
    clear = hit and players[me]["hand_count"] == 1
    if not hit:
        hp[me] = max(0, hp[me] - (die if spell == 1 else 1))
    else:
        if spell == 4 and g["secret_slots"]:
            secrets[me] += 1
        hp[me] = min(6, hp[me]+{2: 1, 3: die, 8: 1}.get(spell, 0))
        for i in range(len(players)):
            offset = (i-me) % len(players)
            if offset and (spell <= 2 or (spell in [5, 6] and offset == 1)
                           or (spell in [5, 7] and offset == len(players)-1)):
                hp[i] = max(0, hp[i] - (die if spell == 1 else 1))
            if clear and offset:
                hp[i] = 0
    if min(hp) > 0:
        assert branch["payout"] is None
        if hit:
            state = [dict(p, hp=hp[i], secret_count=secrets[i]) for i, p in enumerate(players)]
            state[me]["hand_count"] -= 1
            slots = g["secret_slots"][1:] if spell == 4 else g["secret_slots"]
            return dict(g, players=state, secret_slots=slots)
        return None
    gains = [secrets[i]+(3 if me == i else 1) if life else 0 for i, life in enumerate(hp)]
    over = [i for i, p in enumerate(players) if p["score"] + gains[i] >= 8]
    best = max(((gains[i], hp[i]) for i in over), default=None)
    champions = [i for i in over if (gains[i], hp[i]) == best]
    assert branch["payout"] == dict(hp=hp, gains=gains, winners=champions)
    if champions:
        close(branch["value"], int(me in champions)/len(champions))


# The offline table is an independent way to check the server's treatment
# of new first seats and points carried into later rounds. Four-seat games
# can have an additional seat-specific correction, tested in Rust.
_EQUITY = None


def prize_share(state, pay, omit):
    global _EQUITY
    me, ps = state["turn"], state["players"]
    n = len(ps)
    gains = pay["gains"].copy()
    gains[omit] = 3 + ps[me]["secret_count"] if omit == me else 0
    scores = [p["score"] + gains[i] for i, p in enumerate(ps)]
    over = [i for i, v in enumerate(scores) if v >= 8]
    if over:
        ranks = {i: (gains[i], pay["hp"][i]) for i in over}
        high = max(ranks.values())
        return int(ranks.get(me) == high)/sum(x == high for x in ranks.values())
    if n == 4:
        return None
    if _EQUITY is None:
        _EQUITY = (Path(__file__).resolve().parents[1]/"models/round4/round-equity.bin").read_bytes()
    # Rotate the next starter to zero. Our acting seat will go last.
    first = (me + 1) % n
    key = sum(scores[(first+j) % n] * 8**j for j in range(n))
    row = sum(size*8**size for size in range(2, n)) + n*key
    return struct.unpack_from("<f", _EQUITY, 4*(row+n-1))[0]


def check_walk(g, item, lesson):
    """Replay every retained contingency. Local outcome probabilities
    must multiply back to the same route masses and match settlements."""
    actor = lesson["seat"]
    routes, dice, outcomes, settlements = Counter(), {}, Counter(), Counter()
    balance, unknown = Counter(), Counter()

    def visit(state, rows, value, moves, die=0, weight=1., spent=()):
        spell = moves[-1]
        assert len(moves) <= g["players"][actor]["hand_count"]
        assert moves == tuple(sorted(moves))
        assert len(rows) == len({(b["hit"], b["die"], b["secret"]) for b in rows})
        close(1., sum(b["chance"] for b in rows))
        close(value, sum(b["chance"] * b["value"] for b in rows))
        for hit in (True, False):
            matching = [b for b in rows if b["hit"] is hit]
            if not matching:
                continue
            if spell == 1 or spell == 3 and hit and state["players"][actor]["hp"] < 5:
                assert [b["die"] for b in matching] == [1, 2, 3]
                for roll in matching:
                    close(matching[0]["chance"], roll["chance"])
            else:
                assert all(not b["die"] for b in matching)
            if any(b["secret"] for b in matching):
                assert hit and spell == 4 and state["secret_slots"]
                assert all(1 <= b["secret"] <= 8 for b in matching)
        for b in rows:
            assert b["chance"] > 0 and -.000001 <= b["value"] <= 1.000001
            if len(moves) > 1:
                assert "echo" not in b
            chance = weight * b["chance"]
            first = b["die"] if len(moves) == 1 else die
            after = immediate(state, spell, b)
            used = spent + ((spell,) if b["hit"] else ()) + ((b["secret"],) if b["secret"] else ())
            assert all(v <= lesson["unseen"][k] for k, v in Counter(used).items())
            reply = b["follow"]
            children = b.get("next")
            assert bool(children) == bool(reply and reply["spell"])
            if reply:
                assert after and b["hit"] and not b["payout"]
                close(b["value"], reply["value"])
                assert 0 <= reply["stop"] <= reply["value"] + 1e-8
                if alt := reply.get("alternative"):
                    assert spell <= alt["spell"] <= 8 and alt["spell"] != reply["spell"]
                    assert 0. < alt["probability"] <= 1.000001
                    assert used.count(alt["spell"]) < lesson["unseen"][alt["spell"]]
                    assert 0 <= alt["value"] <= reply["value"] + 1e-8
                if children:
                    visit(after, children, b["value"], moves + (reply["spell"],), first, chance, used)
                    continue
                close(reply["stop"], reply["value"])
            p = b["payout"]
            if not p:
                outcomes["pass"] += chance
                continue
            if b["hit"]:
                clear = state["players"][actor]["hand_count"] == 1
                outcomes["clear" if clear else "strike"] += chance
                out = () if clear else tuple(i for i, hp in enumerate(p["hp"]) if hp == 0)
                key = (moves, clear, out, p["gains"][actor])
                routes[key] += chance
                dice.setdefault(key, set()).add(first)
                balance["won"] += chance*b["value"]
                for i in range(len(state["players"])):
                    if p["gains"][i] == (3+g["players"][actor]["secret_count"] if i == actor else 0):
                        continue
                    after = prize_share(g, p, i)
                    if after is None:
                        unknown[i] += chance
                    else:
                        balance[i] += chance*(after - b["value"])
            else:
                outcomes["backfire"] += chance
            champs = p["winners"]
            if actor in champs:
                if len(champs) > 1:
                    settlements["split"] += chance
                    settlements["share"] += chance / len(champs)
                else:
                    settlements["win"] += chance
            else:
                settlements["loss" if champs else "another_round"] += chance

    visit(g, item["branches"], item["value"], (item["spell"],))
    for k in ("pass", "backfire", "clear", "strike"):
        close(outcomes[k], item["outcomes"][k])
    for k, v in item["outcomes"]["settlement"].items():
        close(settlements[k], v)
    assert len(item["finishes"]) == len(routes)
    assert bool(item.get("prizes")) == bool(routes)
    if routes:
        prizes = item["prizes"]
        assert len(prizes["without"]) == len(g["players"])
        close(prizes["when_won"], balance["won"]/sum(routes.values()))
        for i, value in enumerate(prizes["without"]):
            assert 0 <= value+1e-7 <= 1.000001
            close(value, item["value"]+balance[i], unknown[i]+1e-7)
    for path in item["finishes"]:
        key = (tuple(path["spells"]), path["clear"], tuple(sorted(path["targets"])), path["gain"])
        close(routes[key], path["chance"])
        assert dice[key] == set(path["dice"] or [0])


def check_gambit(g, plan, moves, positive=True):
    """Both rolls are conditional. Only use public HP, scores and visible stones."""
    actor, players = g["turn"], g["players"]
    nxt = (actor + 1) % 4
    assert len(players) == 4 and 1 in players[nxt]["hand"] and players[actor]["hp"] > 3
    assert 0 <= min(plan["replies"]) <= max(plan["replies"]) <= 1
    changes = [plan[k+"_change"] for k in ("trust", "guard", "ignore")]
    if positive:
        close(moves[1], plan["expected"])
        close(moves[plan["normal"]], plan["ordinary"])
    else:
        assert 1 not in moves and plan["normal"] in moves
    weights = plan["weights"]
    close(sum(weights), 1.)
    assert len(weights) == 3 and min(weights) >= 0 and weights[2] >= .125
    assert 0 <= plan["expected"] <= 1 and 0 <= plan["ordinary"] <= 1 and plan["margin"] >= .003
    gain = plan["expected"] - plan["ordinary"]
    close(gain, sum(v*w for v, w in zip(changes, weights)))
    assert plan["checks"] == [gain > plan["margin"], changes[1] >= -.10, changes[0] > .02,
                              changes[0] - changes[2] > .02, plan["replies"][2] > plan["replies"][0] + .10]
    assert all(plan["checks"]) == positive
    for missed, faces in enumerate(plan["winning_rolls"], 1):
        results = []
        for rolled in (1, 2, 3):
            hp = [max(0, p["hp"] - (missed if i == actor else 0) - (rolled if i != nxt else 0))
                  for i, p in enumerate(players)]
            if players[nxt]["hand_count"] == 1:
                hp = [v if i == nxt else 0 for i, v in enumerate(hp)]
            if min(hp):
                continue
            gains = [p["secret_count"] + (3 if i == nxt else 1) if hp[i] else 0
                     for i, p in enumerate(players)]
            ranked = {i: (gains[i], hp[i]) for i, p in enumerate(players) if p["score"] + gains[i] >= 8}
            if nxt in ranked and all(ranked[nxt] > v for j, v in ranked.items() if j != nxt):
                results.append(rolled)
        assert faces == results, (missed, faces, results)
    assert len(plan["winning_rolls"]) == 3


def check_awards(g, route):
    """Replay the public part of every multi-cast payout. A route can
    have different match winners depending on the first healing die."""
    me, ps = g["turn"], g["players"]
    n = len(ps)
    awards = route.get("awards", [])
    moves = route["spells"]
    gains = [1 + p["secret_count"] if not route["clear"] and i not in route["targets"] else 0
             for i, p in enumerate(ps)]
    gains[me] = route["gain"]
    eligible = [i for i, p in enumerate(ps) if p["score"] + gains[i] >= 8]
    if not eligible:
        assert not awards
        return
    close(sum(a["chance"] for a in awards), route["chance"])
    unique = set()
    for arm in awards:
        first, pay = arm["die"], arm["payout"]
        assert arm["chance"] > 0 and first in (route["dice"] or [0])
        key = (first, *pay["hp"])
        assert key not in unique
        unique.add(key)
        assert pay["gains"] == gains
        hp = [p["hp"] for p in ps]
        lo = hi = hp[me]
        for step, k in enumerate(moves):
            if k == 3:
                lo += first if step == 0 and first else 1
                hi += first if step == 0 and first else 3
            elif k in (2, 8):
                lo += 1
                hi += 1
            for j in range(1, n):
                if k <= 2 or (k in (5, 6) and j == 1) or (k in (5, 7) and j == n-1):
                    i = (me+j) % n
                    hp[i] = max(0, hp[i] - (first if k == 1 else 1))
        assert min(lo, 6) <= pay["hp"][me] <= min(hi, 6)
        assert all(h == (0 if route["clear"] else hp[i]) for i, h in enumerate(pay["hp"]) if i != me)
        rank = lambda k: (gains[k], pay["hp"][k])
        best = max(map(rank, eligible))
        assert pay["winners"] == [k for k in eligible if rank(k) == best]


def check_finish(g, line, lesson):
    """Verify each advertised successful sequence against HP, order and payout."""
    me = lesson["seat"]
    n = len(g["players"])
    hand = g["players"][me]["hand_count"]
    lines = line["finishes"]
    if restricted := line.get("without_follow"):
        assert len(restricted) == 9
        for k, v in enumerate(restricted):
            assert line["one_cast"] - 1.e-8 <= v <= line["value"] + 1.e-8
            if k <= 1 or k < line["spell"] or not line["spell"] or hand == 1:
                close(v, line["value"])
            if not lesson["probabilities"][k]:
                close(v, line["value"])
    caps = line["limits"]
    assert len(caps) == 5 and all(x <= y + 1.e-8 for x, y in zip(caps, caps[1:]))
    close(caps[0], line["one_cast"])
    for v in caps[hand-1:]:
        close(v, line["value"])
    clear = line["outcomes"]["clear"]
    close(clear, sum(x["chance"] for x in lines if x["clear"]))
    close(line["outcomes"]["strike"], sum(x["chance"] for x in lines if not x["clear"]))
    assert all(x["chance"] >= y["chance"] for x, y in zip(lines, lines[1:]))
    mass = Counter()
    for route in lines:
        for arm in route.get("awards", []):
            champs = arm["payout"]["winners"]
            if me not in champs:
                mass["loss"] += arm["chance"]
            elif len(champs) == 1:
                mass["win"] += arm["chance"]
            else:
                mass["split"] += arm["chance"]
                mass["share"] += arm["chance"]/len(champs)
    end = line["outcomes"]["settlement"]
    for name in ("win", "split", "share"):
        close(end[name], mass[name])
    # A backfire can lose immediately but cannot win or share a victory.
    assert mass["loss"] <= end["loss"] + 1e-7
    assert end["loss"] <= mass["loss"] + line["outcomes"]["backfire"] + 1e-7
    for r in lines:
        moves, dice, chance = r["spells"], r["dice"], r["chance"]
        assert moves == sorted(moves) and moves[0] == line["spell"] >= g["minimum"]
        assert 0 < chance <= 1.000001
        assert len(moves) <= hand and r["clear"] == (len(moves) == hand)
        assert all(k in range(1, 9) for k in moves)
        for k, v in Counter(moves).items():
            assert v <= lesson["unseen"][k]
            assert lesson["probabilities"][k] + 1e-9 >= chance
        assert moves.count(1) <= 1
        assert len(dice) == len(set(dice)) and set(dice) <= {1, 2, 3}
        if moves[0] == 1:
            assert dice
        gain = 3 + g["players"][me]["secret_count"] + min(moves.count(4), len(g["secret_slots"]))
        assert r["gain"] == gain
        check_awards(g, r)
        for first in dice or [1]:
            # Subsequent heals cannot affect damage to any opponent.
            hp = [p["hp"] for p in g["players"]]
            for k in moves:
                assert min(hp) > 0
                for j in range(1, n):
                    side = k == 5 and j in (1, n-1) or k == 6 and j == 1 or k == 7 and j == n-1
                    if k <= 2 or side:
                        hp[(me+j) % n] -= first if k == 1 else 1
            killed = [(me+j) % n for j in range(1, n) if hp[(me+j) % n] <= 0]
            assert r["targets"] == ([] if r["clear"] else killed)
            assert r["clear"] or killed
        # Finishing with an empty hand requires owning this exact multiset.
        if r["clear"]:
            same = next((h for h in lesson["hands"] if h["stones"] == moves), None)
            mass = same["probability"] if same else lesson["hands"][-1]["probability"]
            assert chance <= mass * (len(dice)/3 if dice else 1.) + 1e-7


def compare_signals(g, a, lines):
    signals = a["signals"]
    if len(lines) < 2 or a["misdirection"]:
        assert signals is None
        return
    states = signals["states"]
    assert len(states) == 8
    for mask, state in enumerate(states):
        v = state["values"]
        assert len(v) == 9 and set(lines) == {k for k, x in enumerate(v) if x is not None}
        assert all(-1e-8 <= v[k] <= 1.000001 for k in lines)
        assert state["spell"] == max(lines, key=lambda k: (v[k], k))
        if not signals["can_read"] or not g["sequence"]:
            assert state == states[mask | 1]
        if g["players"][g["turn"]]["hp"] == 1:
            assert state == states[mask | 4]
        for k, line in lines.items():
            if not k or not any(b.get("echo") for b in line["branches"]):
                close(v[k], states[mask | 4]["values"][k])
            if not k:
                close(v[k], states[mask | 2]["values"][k])
    # A separate two-way intervention keeps the same incoming belief
    # and personal miss mark. Only the listener rows are changed.
    calls = signals.get("sequence")
    assert bool(calls) == any(q["follow"] is not None for row in lines.values() for q in row["branches"])
    if calls:
        for key, baseline in (("quiet", 5), ("first", 7)):
            entry = calls[key]
            values = entry["values"]
            assert set(lines) == {i for i, v in enumerate(values) if v is not None}
            assert all(-1e-8 <= values[k] <= 1.000001 for k in lines)
            assert entry["spell"] == max(lines, key=lambda k: (values[k], k))
            for k, row in lines.items():
                # A spell that immediately passes or resolves under
                # every outcome cannot be sensitive to any later call.
                if all(q["follow"] is None for q in row["branches"]):
                    close(values[k], states[baseline]["values"][k])
    assert states[7]["spell"] == a["initial"]
    for k, line in lines.items():
        v = [s["values"][k] for s in states]
        close(v[7], line["value"])
        # Directly average all six insertion orders, independent of the UI.
        terms = Counter()
        for order in itertools.permutations((1, 2, 4)):
            mask = 0
            for bit in order:
                terms[bit] += (v[mask | bit] - v[mask]) / 6
                mask |= bit
        close(sum(terms.values()) + v[0], line["value"])
    for test in a["tests"]:
        switch = {"count_only": 1, "unheard": 2, "miss_mark": 4}.get(test["kind"])
        if switch:
            state = states[7 ^ switch]
            for k in lines:
                close(test["values"][k], state["values"][k])
            if switch > 1:
                assert test["spell"] == state["spell"] and not test["discretion"]


def check_snapshot(lesson, item):
    """All rows refer to the same current hand, in final rank order."""
    hands = lesson["hands"]
    probs, masses = item["probabilities"], item["hands"]
    assert len(probs) == 9 and len(masses) == len(hands)
    assert all(-1e-9 <= p <= 1.000001 for p in probs + masses)
    assert sum(masses) <= 1.000001
    if lesson["alternatives"] <= 3:
        close(sum(masses), 1)
    for k, p in enumerate(probs):
        if not lesson["unseen"][k] or lesson["draws_after_miss"][k] == 0:
            close(p, 0.)
        present = sum(m for h, m in zip(hands, masses) if k in h["stones"])
        # All the unlisted hands combined give an upper bound as well.
        assert present - 1e-8 <= p <= 1 - sum(masses) + present + 1e-8


def check_history(g, lesson):
    reading = lesson.get("reading")
    if not reading:
        return
    steps = reading["steps"]
    assert 1 <= len(steps) <= 32 and len(steps)*lesson["alternatives"] <= 8192
    assert lesson["alternatives"] > 1
    seq = 0
    clues = {c["sequence"]: c for c in lesson["clues"]}
    for row in steps:
        assert seq < row["sequence"] <= g["sequence"]
        seq = row["sequence"]
        assert 0 <= row["player"] < len(g["players"]) and row["player"] != lesson["seat"]
        assert row["action"]["type"] in ("cast", "stop")
        if seq in clues:
            for field in ("action", "success", "player"):
                assert row[field] == clues[seq][field]
        check_snapshot(lesson, row["before"])
    if reading["from_count"]:
        for p, q in zip(steps[0]["before"]["probabilities"], lesson["physical"]):
            close(p, q)
        for p, hand in zip(steps[0]["before"]["hands"], lesson["hands"]):
            close(p, hand["counted"])
    check_snapshot(lesson, reading["heard"])
    changes = reading["revisions"]
    if changes:
        assert len(g["players"]) == 4 and g["phase"] == "playing" and g["turn"] == lesson["seat"]
        assert [v["stone"] for v in changes] == [i for i, p in enumerate(lesson["probabilities"]) if p > 0]
        for change in changes:
            check_snapshot(lesson, change["without"])
    else:
        for p, q in zip(reading["heard"]["probabilities"], lesson["probabilities"]):
            close(p, q)
        for p, hand in zip(reading["heard"]["hands"], lesson["hands"]):
            close(p, hand["probability"])


def confidence(lesson, lines):
    a = lesson["analysis"]
    span = a.get("confidence")
    if span is None:
        return
    points = span["points"]
    first, last = points[0], points[-1]
    low, high = first["probability"], last["probability"]
    event = span["stone"]
    pick = action_id(lesson["action"])
    assert not a.get("misdirection") and 5 <= len(points) <= 9
    assert last["spell"] == pick and abs(high - low) > .0599999
    if span["earlier"]:
        old = a["repeat"]
        assert event == old["spell"] and not old["secret"]
        close(low, old["conditional"])
        assert abs(high - low) >= .1
    else:
        probe, = [t for t in a["tests"] if t["kind"] == "recount" and t["stone"] == event]
        close(low, probe["counted"])
        assert first["spell"] == probe["spell"] != pick
        assert first["values"] == probe["values"]
        assert first["discretion"] == probe["discretion"]
    if event is None:
        close(high, lesson["hands"][0]["probability"])
    else:
        close(high, lesson["probabilities"][event])
    for k in lines:
        close(last["values"][k], lines[k]["value"])
    switches = []
    previous = None
    for point in points:
        p = point["probability"]
        assert 0 < p < 1
        if previous:
            d = p - previous["probability"]
            assert d * (high - low) > 0
            key = "spell" if first["spell"] != pick else "discretion"
            if previous[key] != point[key]:
                switches.append(abs(d))
        previous = point
        if pick:
            # Re-weighted joint hands, not an interpolation of the scores.
            t = (p - low) / (high - low)
            close(point["hit"], (1-t)*first["hit"] + t*lesson["probabilities"][pick])
            if event == pick:
                close(point["hit"], p)
            if event is None:
                included = float(pick in lesson["hands"][0]["stones"])
                remaining = (lesson["probabilities"][pick] - high*included) / (1-high)
                close(point["hit"], p*included + (1-p)*remaining)
        else:
            assert "hit" not in point
        values = {k: v for k, v in enumerate(point["values"]) if v is not None}
        assert values.keys() == lines.keys() and all(-1e-8 <= v <= 1.0000001 for v in values.values())
        assert point["discretion"] == (max(values.values()) > values[point["spell"]] + 1e-12)
    assert switches and switches[-1] <= .0180001


def repeat_forecast(g, lesson):
    r = lesson["analysis"]["repeat"]
    s, seat = r["spell"], lesson["seat"]
    assert 0 < r["first"] <= 1.000001 and 0 <= r["pair"] <= r["first"] + 1e-12
    assert 0 <= r["conditional"] <= 1.000001
    assert g["turn"] == seat and g["sequence"] == r["number"] + int(bool(r["secret"]))
    assert 1 <= g["minimum"] == s <= 8
    if r["secret"]:
        assert s == 4 and g["players"][seat]["secrets"][-1] == r["secret"]
    else:
        close(r["conditional"], r["pair"]/r["first"])
    if len(g["players"]) != 4:
        close(r["conditional"], lesson["probabilities"][s])
    if not lesson["unseen"][s]:
        close(r["conditional"], 0.)
    if v := lesson["analysis"].get("revisit"):
        assert (v["number"], v["spell"], v["secret"]) == (r["number"], s, r["secret"])
        if v["expanded"] or not v["secret"]:
            close(v["probabilities"][s], r["conditional"])
        else:
            close(v["probabilities"][s], r["pair"]/r["first"])


def revisit(g, lesson):
    a = lesson["analysis"]
    r = a["revisit"]
    t = g["last_transition"]
    s = r["spell"]
    old = r["expected"]
    assert not a["misdirection"] and t["player"] == lesson["seat"]
    assert r["number"] + bool(r["secret"]) == g["sequence"]
    assert s == g["minimum"] and 0 < r["chance"] <= 1.000001
    if r["secret"]:
        assert s == 4 and t["action"]["type"] == "take_secret"
        assert r["secret"] == g["players"][g["turn"]]["secrets"][-1]
    else:
        assert not r["expanded"] and t["success"] and t["action"]["spell"] == s
    assert all(0 <= p <= 1.000001 for p in r["probabilities"])
    assert old["spell"] != action_id(lesson["action"])
    assert old["spell"] == 0 or old["spell"] >= s
    assert old["value"] >= old["stop"]
    if "alternative" in old:
        other = old["alternative"]
        close(other["probability"], r["probabilities"][other["spell"]])
    if old["spell"]:
        assert r["probabilities"][old["spell"]] > 0
    if old["spell"] == a["initial"]:
        assert a["discretion"] and "tests" not in r
        return
    tests = r["tests"]
    assert "scope" in tests and ("table" not in tests or len(g["players"]) == 4)
    if "hand_scope" in tests:
        assert "hand" in tests
        assert all(k == "hand_scope" or z["spell"] != old["spell"] for k, z in tests.items())
    moves = {x["spell"] for x in a["lines"]}
    for key, z in tests.items():
        values = {i: v for i, v in enumerate(z["values"]) if v is not None}
        assert set(values) <= moves and 0 in values
        assert z["spell"] == max(values, key=lambda k: (values[k], k))
        assert all(0 <= v <= 1.000001 for v in values.values())
        if key in ("hand", "table"):
            assert set(values) == moves
    if item := r.get("carried"):
        assert "hand" in tests
        values = {i: v for i, v in enumerate(item["values"]) if v is not None}
        assert set(values) == moves and item["spell"] in moves
        assert max(values.values()) - values[item["spell"]] <= .0450001
    # Away from the four-seat calibration, re-pricing the same branch
    # on the earlier search horizon should reproduce it exactly.
    if len(g["players"]) != 4 and (r["expanded"] or not r["secret"]):
        assert "hand" not in tests and "table" not in tests
        scoped = tests["scope"]
        assert scoped["spell"] == old["spell"]
        close(scoped["values"][old["spell"]], old["value"])
        close(scoped["values"][0], old["stop"])


def link_pages(earlier, case, counts):
    """Check a page recomputed on demand against the actual preceding lesson."""
    first, g = earlier["game"], case["game"]
    before, now = earlier["lesson"], case["lesson"]
    if (earlier["example"] != case["example"] or first["round"] != g["round"]
            or first["turn"] != g["turn"] or not before["analysis"] or not now["analysis"]):
        return
    transition = g["last_transition"]
    take = transition["action"]["type"] == "take_secret"
    if first["sequence"] + (2 if take else 1) != g["sequence"]:
        return
    seat = g["turn"]
    if transition["player"] != seat or not (take or transition["success"]):
        return
    s = 4 if take else transition["action"]["spell"]
    a, b = before["analysis"], now["analysis"]
    if a["misdirection"] or b["misdirection"]:
        return
    match = next((x for x in a["lines"] if x["spell"] == s), None)
    if not match:
        assert "revisit" not in b
        return
    secret = g["players"][seat]["secrets"][-1] if take else 0
    outcomes = [q for q in match["branches"] if q["hit"] and q["secret"] in (0, secret)]
    if s == 1:
        other = (seat + 1) % len(g["players"])
        diff = first["players"][other]["hp"] - g["players"][other]["hp"]
        outcomes = [q for q in outcomes if q["die"] == diff]
    if s == 3:
        hp = first["players"][seat]["hp"]
        outcomes = [q for q in outcomes if min(hp + (q["die"] or 1), 6) == g["players"][seat]["hp"]]
    assert outcomes
    q = outcomes[0]
    repeat = b["repeat"]
    close(repeat["first"], before["probabilities"][s])
    assert repeat["number"] == first["sequence"]+1 and repeat["spell"] == s
    assert repeat["secret"] == secret
    counts["same spell"] += int(bool(repeat["pair"]))
    counts["visible face"] += int(bool(secret))
    expected = q["follow"]
    counts["same turn"] += 1
    if not expected or any(z["follow"] != expected for z in outcomes):
        assert "revisit" not in b
        return
    counts["known"] += 1
    followed = s == action_id(before["action"])
    if followed and len(g["players"]) == 4:
        counts["four followed"] += 1
    if expected["spell"] == action_id(now["action"]):
        assert "revisit" not in b
        return
    counts["new choice"] += 1
    r = b["revisit"]
    assert expected == r["expected"] and r["number"] == first["sequence"] + 1
    assert r["advised"] == action_id(before["action"]) and r["spell"] == s
    assert r["expanded"] == bool(q["secret"]) and r["secret"] == secret
    close(r["chance"], q["chance"])
    if expected["spell"]:
        close(r["probabilities"][expected["spell"]], sum(y["chance"] for y in q["next"] if y["hit"]))
    if followed and len(g["players"]) == 4:
        counts["four changed"] += 1
        counts["four " + ("planner" if expected["spell"] != b["initial"] else "listener only")] += 1
        if "tests" in r:
            for k, test in r["tests"].items():
                if test["spell"] == expected["spell"]:
                    counts[k + " restores"] += 1


def verify(g, lesson):
    me, n = lesson["seat"], len(g["players"])
    check_history(g, lesson)
    for h in lesson["hands"]:
        if h["counted"] is not None:
            assert 0 < h["counted"] <= 1.000001
            for k in h["stones"]:
                assert h["counted"] <= lesson["physical"][k] + 1e-8
            if not g["sequence"]:
                close(h["counted"], h["probability"])
    clues = {c["sequence"]: c for c in lesson["clues"]}
    assert len(clues) == len(lesson["clues"])
    for num, clue in clues.items():
        assert num <= g["sequence"] and clue["player"] != me
        assert clue["action"]["type"] in ("cast", "stop")
        for i, rates in enumerate(clue["chances"]):
            if rates:
                absent, present = rates
                assert 0 <= min(rates) <= max(rates) <= 1.000001
                p = clue["without"][i]
                joint = p*present
                close(clue["with"][i], joint/(joint+(1-p)*absent))
    a = lesson["analysis"]
    if not a:
        assert lesson["reason"] in ("secret", "observing", "only_action")
        return
    assert me == g["turn"] and g["phase"] == "playing"
    moves = {action_id(e["action"]): e["value"] for e in lesson["estimates"]}
    chosen = action_id(lesson["action"])
    lines = {v["spell"]: v for v in a["lines"]}
    assert len(lines) == len(a["lines"])
    compare_signals(g, a, lines)
    confidence(lesson, lines)
    if "repeat" in a:
        repeat_forecast(g, lesson)
    if "revisit" in a:
        assert "repeat" in a
        revisit(g, lesson)
    assert a["initial"] == max(lines, key=lambda k: (lines[k]["value"], k))
    if offer := a.get("declined"):
        assert not a["misdirection"] and chosen == offer["normal"] and lesson["probabilities"][1] == 0
        check_gambit(g, offer, moves, positive=False)
    if a["misdirection"]:
        assert set(moves) == {1, a["misdirection"]["normal"]}
        assert chosen == 1 and 1 not in lines and not a["tests"]
        assert lesson["probabilities"][1] == 0 and moves[1] > moves[a["misdirection"]["normal"]]
        heard, _, ignored = a["misdirection"]["replies"]
        assert ignored > heard+.10
        check_gambit(g, a["misdirection"], moves)
    else:
        assert set(moves) == set(lines)
        if a["discretion"]:
            d = a["discretion"]
            assert d["normal"] == a["initial"] and d["normal"] != chosen
            assert len(d["advantage"]) == n and d["advantage"][me] == 0
            assert moves[chosen]+sum(d["advantage"]) > moves[a["initial"]]
            listeners = {p["seat"]: p for p in d["listeners"]}
            assert me not in listeners and len(listeners) == len(d["listeners"])
            assert 0 < d["limit"] <= .045

            def rerank(skip):
                best = a["initial"]
                def adjusted(k):
                    return moves[k] - sum(p["costs"][k] for seat, p in listeners.items() if seat != skip)
                threshold = moves[best]-d["limit"]
                for k in sorted(moves):
                    if moves[k] > threshold and adjusted(k) > adjusted(best)+1.e-12:
                        best = k
                return best

            assert rerank(None) == chosen
            for i, listener in listeners.items():
                for key in ("visible", "average"):
                    close(sum(listener[key]), 1.)
                    assert all(0 <= p <= 1.000001 for p in listener[key])
                cost = listener["costs"]
                close(d["advantage"][i], cost[d["normal"]] - cost[chosen])
                assert rerank(i) == listener["without"]
                tested = set()
                for swap in listener.get("swaps", []):
                    stone = swap["stone"]
                    assert stone in g["players"][i]["hand"] and stone not in tested
                    tested.add(stone)
                    assert d["advantage"][i] > 1.e-8
                    alts = set()
                    for trial in swap["alternatives"]:
                        to = trial["stone"]
                        assert to != stone and 1 <= to <= 8 and to not in alts
                        alts.add(to)
                        assert lesson["unseen"][to] > 0
                        assert lesson["unseen"][to] + 1e-7 >= lesson["mean_hand"][to]
                        assert 0 <= trial["normal"] <= 1.000001
                        assert 0 <= trial["chosen"] <= 1.000001 - trial["normal"]
                    assert alts
                for k, c in enumerate(cost):
                    assert c*(listener["visible"][k]-listener["average"][k]) >= -1e-10
        else:
            assert chosen == a["initial"]
    for spell, item in lines.items():
        check_finish(g, item, lesson)
        check_walk(g, item, lesson)
        ev, branches, outcomes = item["value"], item["branches"], item["outcomes"]
        if not a["misdirection"]:
            close(ev, moves[spell])
        close(ev, a["reference"]+sum(item["factors"].values()), 1e-6)
        effects = item["occlusion"]
        assert set(effects) == set(item["factors"])
        assert effects["settlement"] == 0.
        for effect in effects.values():
            assert -1e-6 <= ev-effect <= 1.000001
            assert abs(effect) < outcomes["pass"] + 1e-6
        if spell == 0:
            close(ev, a["reference"])
            assert max(map(abs, effects.values())) < 1.e-6
        close(ev, sum(b["chance"]*b["value"] for b in branches))
        close(1., sum(b["chance"] for b in branches))
        close(lesson["probabilities"][spell], sum(b["chance"] for b in branches if b["hit"]))
        for b in branches:
            assert 0 < b["chance"] <= 1+1e-9
            echo = b.get("echo")
            assert bool(echo) == (b["hit"] is False and b["payout"] is None)
            if echo:
                assert len(echo["cues"]) == n - 1
                if "responses" in echo:
                    subset = echo["responses"]
                    assert len(subset) == 1 << (n-1)
                    assert all(-1e-9 <= v <= 1.000001 for v in subset)
                    close(subset[0], echo["counts_only"])
                    close(subset[-1], b["value"])
                    if "reversed" in echo:
                        changed = sum(1 << j for j, (p, q) in enumerate(echo["cues"]) if q < p < 1.)
                        assert changed
                        mirror = echo["reversed"]
                        assert len(mirror) == len(subset)
                        close(mirror[0], subset[0])
                        for mask, value in enumerate(mirror):
                            assert -1e-9 <= value <= 1.000001
                            close(value, mirror[mask & changed])
                    effects = [0.]*(n-1)
                    permutations = list(itertools.permutations(range(n-1)))
                    for order in permutations:
                        mask = 0
                        for j in order:
                            after = mask | (1 << j)
                            effects[j] += (subset[after] - subset[mask])/len(permutations)
                            mask = after
                    close(sum(effects), b["value"] - echo["counts_only"])
                for before, after in echo["cues"]:
                    assert 0 <= after <= before <= 1
                for tag in ("quiet", "counts_only", "response_only"):
                    assert 0 <= echo[tag] <= 1.000001
                counts = (b["value"] - echo["response_only"] + echo["counts_only"] - echo["quiet"]) / 2
                response = (b["value"] - echo["counts_only"] + echo["response_only"] - echo["quiet"]) / 2
                close(echo["quiet"] + counts + response, b["value"])
            if b["secret"]:
                assert b["hit"] and spell == 4 and g["secret_slots"]
            if b["die"]:
                assert spell == 1 or spell == 3 and b["hit"]
            f = b["follow"]
            if f:
                assert b["hit"] and not b["payout"]
                assert not f["spell"] or f["spell"] >= spell
                close(f["value"], b["value"])
                assert f["stop"] <= f["value"]+1e-9
        close(item["one_cast"], sum(b["chance"]*(b["follow"]["stop"] if b["follow"] else b["value"])
                                    for b in branches))
        close(1., sum(outcomes[k] for k in ("clear", "strike", "pass", "backfire")))
        if tally := outcomes.get("settlement"):
            direct, tie, loss = tally["win"], tally["split"], tally["loss"]
            assert min(tally.values()) >= 0
            close(direct + tie + loss + tally["another_round"] + outcomes["pass"], 1)
            assert direct + tie <= outcomes["clear"] + outcomes["strike"] + 1e-8
            assert tie/len(g["players"])-1e-7 <= tally["share"] <= tie/2 + 1e-7
            assert direct + tally["share"] - 1e-6 <= ev <= 1 - loss - tie + tally["share"] + 1e-6
            # Every clear scores its advertised gains and gives zero to all
            # other seats. No later casts or predicted probabilities needed.
            forced = sum(r["chance"] for r in item["finishes"]
                         if r["clear"] and g["players"][me]["score"]+r["gain"] >= 8)
            assert forced <= direct + 1.e-7
            for k,fn in [("win",lambda w:w==[me]), ("split",lambda w:len(w)>1 and me in w),
                         ("loss",lambda w:w and me not in w), ("another_round", lambda w:not w)]:
                mass = sum(b["chance"] for b in branches if b["payout"] and fn(b["payout"]["winners"]))
                assert mass <= tally[k] + 1.e-7
                if all(b["payout"] or b["follow"] is None or not b["follow"]["spell"] for b in branches):
                    close(mass,tally[k])
        if n == 4:
            close(outcomes["pass"], sum(outcomes["next"].values()))
        else:
            assert outcomes["next"] is None
    individual = a.get("score_resets", [])
    if individual:
        assert any(t["kind"] == "fresh_scores" and t["spell"] != chosen for t in a["tests"])
        seats = [i for i,p in enumerate(g["players"]) if p["score"] > 0]
        assert len(seats) >= 2 and [x["seat"] for x in individual] == seats
        for row in individual:
            values, selected = row["values"], row["spell"]
            assert selected in moves and len(values) == 9
            assert {i for i,v in enumerate(values) if v is not None} == set(moves)
            assert all(-1.e-6 <= values[k] <= 1.000001 for k in moves)
            assert row["discretion"] == any(values[k] > values[selected]+1e-12 for k in moves)
            # In positions where this is already a one-point change,
            # the independent threshold trial must be identical.
            for trial in a["tests"]:
                if trial["kind"] == "score" and trial["seat"] == row["seat"] and trial["score"] == 0:
                    assert all(trial[k] == v for k,v in row.items())
    for test in a["tests"]:
        values, selected = test["values"], test["spell"]
        assert selected in moves
        assert all(values[k] is not None and -.00001 <= values[k] <= 1.00001 for k in moves)
        if not test["discretion"]:
            close(values[selected], max(values[k] for k in moves))
        if test["kind"] == "ignore":
            assert test["sequence"] in clues
            assert all(-1e-9 <= p <= 1.000001 for p in test["probabilities"])
            if "hands" in test:
                check_snapshot(lesson, test)
        if test["kind"] == "uncalibrated":
            assert n == 4
            if "reading" in lesson:
                assert lesson["reading"]["revisions"]
        if test["kind"] == "keep_hit":
            h = lesson["hands"][0]
            assert chosen and chosen in h["stones"] and len(h["stones"]) >= 2
            # P(combo | hit) * P(hit) with P(hit) unchanged.
            close(test["after"], h["counted"] * lesson["probabilities"][chosen] / lesson["physical"][chosen])
            assert abs(test["after"] - h["probability"]) >= .03
            assert 0 < test["after"] < lesson["probabilities"][chosen]
            if joint := test.get("extra_hp"):
                assert joint["hp"] == g["players"][me]["hp"] + 1 <= 6
                selected, values = joint["spell"], joint["values"]
                assert selected in moves and len(values) == 9
                assert {k for k,v in enumerate(values) if v is not None} == set(moves)
                assert all(-1.e-6 <= values[k] <= 1.000001 for k in moves)
                assert joint["discretion"] == any(values[k] > values[selected]+1e-12 for k in moves)
        if test["kind"] == "recount":
            k = test["stone"]
            if k is None:
                hand = lesson["hands"][0]
                close(test["before"], hand["probability"])
                close(test["counted"], hand["counted"])
                assert hand["probability"] >= .12 and len(hand["stones"]) >= 2
                assert abs(test["before"]-test["counted"]) >= .03
            else:
                assert 1 <= k <= 8
                close(test["before"], lesson["probabilities"][k])
                close(test["counted"], lesson["physical"][k])
                assert abs(test["before"]-test["counted"]) >= .06
            assert lesson["alternatives"] >= 3
        if test["kind"] == "score":
            p = g["players"][test["seat"]]
            assert 0 <= test["score"] <= 7 and abs(p["score"] - test["score"]) == 1
            if test["score"] > p["score"]:
                assert p["score"] + p["secret_count"] in (4, 6)
        if test["kind"] == "health":
            assert abs(test["hp"]-g["players"][test["seat"]]["hp"]) == 1
        if test["kind"] == "fresh_scores":
            assert any(p["score"] for p in g["players"])


def samples(stream):
    counts, flips, changes = Counter(), Counter(), Counter()
    resets, combined = Counter(), Counter()
    previous = None
    error = 0
    for data in stream:
        case = json.loads(data)
        g, l = case["game"], case["lesson"]
        try:
            verify(g, l)
            if l["reason"] != "secret":
                if previous:
                    link_pages(previous, case, changes)
                previous = case
        except Exception:
            print("Example", case["example"], "at step", g["sequence"], file=sys.stderr)
            raise
        counts[l["reason"]] += 1
        if a := l["analysis"]:
            counts["lines"] += len(a["lines"])
            counts["branches"] += sum(len(x["branches"]) for x in a["lines"])
            keep = next((t for t in a["tests"] if t.get("extra_hp")), None)
            if keep:
                combined["two changes"] += 1
                both = keep["extra_hp"]
                more = next((t for t in a["tests"] if t["kind"] == "health"
                             and t["seat"] == l["seat"] and t["hp"] == both["hp"]), None)
                start, alt = action_id(l["action"]), both["spell"]
                if more and more["spell"] == keep["spell"] == start:
                    combined["neither alone"] += 1
                    if alt != start:
                        combined["only together"] += 1
                        baseline = {x["spell"]: x["value"] for x in a["lines"]}
                        margins = [baseline[start] - baseline[alt], both["values"][alt] - both["values"][start]]
                        margins.extend(t["values"][start] - t["values"][alt] for t in (more, keep))
                        if (l["reason"] == "plan" and min(margins) >= .0001
                                and not any(t["discretion"] for t in (more, keep, both))):
                            combined["visible"] += 1
            if individual := a.get("score_resets"):
                # A joint reset may flip the choice while no individual
                # removal does. Count boards separately from extra trials.
                seats = [i for i,p in enumerate(g["players"]) if p["score"] > 0]
                scores = {i: g["players"][i]["score"] for i in seats}
                leaders = {i for i in seats if scores[i] == max(scores.values())}
                moved = {row["seat"] for row in individual if row["spell"] != action_id(l["action"])}
                resets["boards"] += 1
                resets["trials"] += len(individual)
                resets["changed"] += len(moved)
                resets[("none", "one", "multiple")[min(2, len(moved))]] += 1
                if moved and moved.isdisjoint(leaders):
                    resets["only lower"] += 1
                if len(leaders) > 1 and len(moved) == 1 and moved <= leaders:
                    resets["one tied leader"] += 1
            error = max(error, max(abs(a["reference"]+sum(x["factors"].values())-x["value"]) for x in a["lines"]))
            if l["reason"] == "plan":
                flips.update({t["kind"] for t in a["tests"] if t["spell"] != a["initial"] and not t["discretion"]})
        # Specific teaching examples. The counterfactual must be real.
        if (case["example"], g["sequence"]) == (6, 82):
            assert l["action"]["spell"] == 7 and 0.007 < l["probabilities"][7] < .009
            assert any(t["kind"] == "score" and t["seat"] == 1 and t["spell"] == 8 for t in a["tests"])
        if (case["example"], g["sequence"]) == (72, 63):
            dragon, ghost = (next(x for x in a["lines"] if x["spell"] == k) for k in (1, 2))
            assert l["seat"] == 1 and all(x["outcomes"]["strike"] > .99 for x in (dragon, ghost))
            assert all(3 in r["targets"] for r in dragon["finishes"])
            assert all(3 not in r["targets"] for r in ghost["finishes"])
            assert dragon["value"] - ghost["value"] > .16
            close(dragon["prizes"]["without"][3], dragon["value"])
            assert .004 < ghost["prizes"]["without"][3] - dragon["value"] < .005
        if (case["example"], g["sequence"]) == (7, 47):
            assert l["action"]["spell"] == 6
            assert any(t["kind"] == "ignore" and t["sequence"] == 45 and t["spell"] == 7 for t in a["tests"])
    assert counts["branches"] > 0
    print("Verified", dict(counts), "max decomposition error", error)
    print("Reversals with a new highest value", dict(flips))
    if changes:
        print("Continuations reconstructed", dict(changes))
    if combined:
        print("Hand confidence and health", dict(combined))
    if resets:
        assert resets["boards"] == sum(resets[k] for k in ("none", "one", "multiple"))
        print("Single-seat score comparisons", dict(resets))


if __name__ == "__main__":
    samples(sys.stdin)
