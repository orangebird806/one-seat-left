"""Enumerate successful calls at real handoffs with the rules engine.

python3 tests/mentor_replies.py | node tests/mentor_voice.cjs
Use temporary, seeded games. Exercise each die face. The browser receives
the next seat's visible rack, public counts and the separately scored oracle.
"""
import json
import random
import subprocess
from collections import Counter

from binaries import binary


def handoffs(call):
    rng = random.Random(44214)
    # Collect the first simulation input producing each die face once.
    # Running "cast" in the simulator verifies each requested face again.
    dice = {}

    def after(s, k, seed):
        trial = dict(s, events=[], record_events=True, rng=seed)
        call('restore', state=trial)
        call('step', seat=s['turn'], action=dict(type='cast', spell=k))
        y = call('snapshot')
        assert y['events'][0]['kind'] == 'cast'
        face = y['events'][0]['die'] or 0
        if y['phase'] == 'choose_secret':
            slot = next(i for i, card in enumerate(y['secret_pool']) if card)
            call('step', seat=s['turn'], action=dict(type='take_secret', index=slot))
            y = call('snapshot')
        return y, face

    def explore(s, path):
        actor = s['turn']
        if s['result']:
            assert s['result']['winner'] == seat
            yield dict(path=path, hp=[p['hp'] for p in s['players']], gains=s['result']['gains'],
                       clear=s['result']['reason']=='empty_hand', winners=s['winners'],
                       secrets=len(s['players'][seat]['secrets']), slots=sum(bool(k) for k in s['secret_pool']))
            return
        assert actor == seat
        for k, count in enumerate(s['players'][actor]['hand']):
            if not count or k < s['minimum']:
                continue
            if k in (1, 3) and len(dice) < 3:
                for seed in range(100):
                    _, face = after(s, k, seed)
                    dice[face] = seed
                    if len(dice) == 3:
                        break
                assert set(dice) == {1, 2, 3}
            for die, seed in (sorted(dice.items()) if k in (1, 3) else [(0, 1)]):
                y, face = after(s, k, seed)
                assert face == die
                yield from explore(y, path+[dict(spell=k, die=die)])

    stats = Counter()
    for game in range(20):
        n = 2+game % 4
        call('reset', players=n, seed=8032140+game, first=rng.randrange(n))
        s = call('snapshot')
        while s['phase'] != 'finished':
            seat = s['turn']
            if s['phase'] == 'playing' and s['cast_count'] == 0 and rng.random() < .42:
                me = (seat+n-1) % n
                visible = call('observe', seat=me)
                assert visible['players'][me]['hand'] is None
                # Shrink the example to exactly what a paper reply needs.
                players = [dict(score=p['score'], secret_count=p['secret_count'],
                                hand_count=p['hand_count'], hand=p['hand'] if i == seat else None)
                           for i, p in enumerate(visible['players'])]
                frame = dict(hp=[p['hp'] for p in visible['players']],
                             secrets=players[me]['secret_count'], slots=len(visible['secret_slots']))
                # Represent a freshly collected owl during rehearsal.
                if frame['secrets']:
                    players[me]['secret_count'] -= 1
                    stats['changed_bonus'] += 1
                lines = list(explore(s, []))
                assert lines
                for line in lines:
                    stats['clear' if line['clear'] else 'damage'] += 1
                    stats['new_owl'] += line['slots'] < frame['slots']
                    stats['champion'] += seat in line['winners']
                    stats['giveaway'] += bool(line['winners']) and seat not in line['winners']
                    stats['dragon'] += line['path'][0]['spell'] == 1
                    stats['dream'] += any(x['spell'] == 3 for x in line['path'])
                    stats['twice'] += len(line['path']) > 1 and line['path'][1]['spell'] == line['path'][0]['spell']
                extra = None
                if frame['hp'][me] < 6:
                    shadow = dict(s, players=[dict(p) for p in s['players']])
                    shadow['players'][me]['hp'] += 1
                    extra = min((len(x['path']) for x in explore(shadow, []) if not x['hp'][me]), default=0)
                yield dict(kind='reply', me=me, players=players, frame=frame, lines=lines, extra=extra)
                call('restore', state=s)
            actions = call('legal', seat=seat)
            hits = [x for x in actions if x['type']=='cast' and s['players'][seat]['hand'][x['spell']]]
            action = rng.choice(hits if hits and rng.random() < .34 else actions)
            call('step', seat=seat, action=action)
            s = call('snapshot')
    assert all(stats[k] for k in ('changed_bonus','clear','damage','new_owl','champion','giveaway',
                                   'dragon','dream','twice')), stats


if __name__ == '__main__':
    with subprocess.Popen([binary('magician-simulator')], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding='utf-8') as proc:
        def submit(op, **payload):
            print(json.dumps(dict(op=op, **payload), separators=(',', ':')), file=proc.stdin, flush=True)
            out = json.loads(proc.stdout.readline())
            assert 'error' not in out, out
            return out

        try:
            for data in handoffs(submit):
                print(json.dumps(data, separators=(',', ':')))
        finally:
            proc.stdin.close()
