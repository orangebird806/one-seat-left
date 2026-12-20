"""Compare browser reconstruction with independent forward enumerations.

python3 tests/mentor_reveal.py | node tests/mentor_voice.cjs
python3 tests/mentor_reveal.py --plans | node tests/mentor_voice.cjs
Uses synthetic games in an isolated local simulator. Only the revealed hand
and the public timeline go to the browser routine. The oracle remembers its
own true hand and tries every reassignment of its own draw slots.
"""
import argparse
import contextlib
import itertools
import json
import os
import random
import subprocess
from functools import lru_cache

from pathlib import Path

from binaries import EXT, binary


def possible(final, steps):
    bag = ''.join(sorted(final + ''.join(x['hit'] for x in steps)))
    valid = [set() for _ in steps]

    @lru_cache(None)
    def continue_play(i, hand, deck):
        if i == len(steps):
            return hand == final and not deck
        turn = steps[i]
        if turn['miss'] and turn['miss'] in hand:
            return False
        after = hand
        if turn['hit']:
            if turn['hit'] not in hand:
                return False
            after = hand.replace(turn['hit'], '', 1)
        for add, remaining in split(deck, turn['draw']):
            if continue_play(i + 1, ''.join(sorted(after + add)), remaining):
                valid[i].add(hand)
        return hand in valid[i]

    def split(pool, count):
        if not count:
            yield '', pool
            return
        for selection in set(itertools.combinations(pool, count)):
            rest = pool
            for s in selection:
                rest = rest.replace(s, '', 1)
            yield ''.join(selection), rest

    for start, stock in split(bag, 5):
        continue_play(0, start, stock)
    for step, options in zip(steps, valid):
        assert step['truth'] in options
        yield dict(number=step['number'], possible=sorted(options), draw=step['draw'])


def fixtures(call, coach=None):
    rng = random.Random(334216)
    for seed in range(24):
        n = 2 + seed % 4
        start = rng.randrange(n)
        call('reset', seed=887632 + seed, players=n, first=start)
        state = call('snapshot')
        state['record_events'] = True
        state['events'] = [dict(round=1, player=start, kind='round_start', spell=None, die=None)]
        assert call('restore', state=state)['ok']
        observations = [[] for _ in range(n)]

        def observe():
            if coach is None:
                return
            for i, history in enumerate(observations):
                view = call('observe', seat=i)
                assert view['sequence'] == len(history)
                view['events'] = []
                history.append(view)

        while True:
            steps = [[] for _ in range(n)]
            while True:
                observe()
                player = state['turn']
                if state['phase'] == 'choose_secret':
                    action = dict(type='take_secret', index=next(i for i, x in enumerate(state['secret_pool']) if x))
                else:
                    legal = call('legal', seat=player)
                    action = rng.choice(legal)
                    before = state['players'][player]['hand']
                    # Include some deliberately easy successes to get long
                    # chains, refills and owl branches in a small corpus.
                    hits = [a for a in legal if a['type'] == 'cast' and before[a['spell']]]
                    if hits and rng.random() < .31:
                        action = rng.choice(hits)
                    row = dict(number=state['sequence'] + 1, hit='', miss='', truth=flatten(before))
                    if action['type'] == 'cast':
                        k = action['spell']
                        row['hit' if before[k] else 'miss'] = str(k)
                    steps[player].append(row)
                assert call('step', seat=player, action=action)['ok']
                after = call('snapshot')
                if action['type'] != 'take_secret':
                    row['draw'] = len(state['deck']) - len(after['deck'])
                if after['result'] and after['result']['reason'] == 'backfire':
                    last = dict(turn=player, players=[
                        dict(score=p['score'], hp=p['hp'], secret_count=len(p['secrets']))
                        for p in state['players']])
                state = after
                if after['result']:
                    break
            observe()
            for me, own in enumerate(steps):
                if not own:
                    continue
                final = flatten(state['players'][me]['hand'])
                end = call('observe', seat=me)
                for j, seat in enumerate(end['players']):
                    seat['hand'] = [int(x) for x in final] if j == me else None
                    seat['secrets'] = None
                end['events'] = [e for e in end['events'] if e['round'] == end['round']]
                assert end['events'][0]['kind'] == 'round_start'
                answers = list(possible(final, own))
                if coach is not None:
                    for answer, move in zip(answers, own, strict=True):
                        # Stop at the decision. Only the test receives the
                        # public end, separately from the earlier forecast.
                        views = observations[me][:answer['number']]
                        before = views[-1]
                        assert before['players'][me]['hand'] is None
                        print(json.dumps(views, separators=(',', ':')), file=coach.stdin, flush=True)
                        lesson = json.loads(coach.stdout.readline())
                        assert 'error' not in lesson, lesson.get('error')
                        answer.update(game=before, lesson=lesson,
                                      played=int(move['hit'] or move['miss'] or 0))
                yield dict(kind='reveal', end=end, answers=answers,
                           backfire=last if end['result']['reason']=='backfire' and me==player else None)
            if state['phase'] == 'finished':
                break
            assert call('step', seat=state['turn'], action=dict(type='next_round'))['ok']
            state = call('snapshot')


def flatten(hand):
    return ''.join(str(i) * m for i, m in enumerate(hand))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--plans', action='store_true', help='Also replay predictions made before each move')
    args = parser.parse_args()
    with contextlib.ExitStack() as group:
        def program(exe):
            return group.enter_context(subprocess.Popen(
                [exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding='utf-8'))

        proc = program(binary('magician-simulator'))
        example = binary('magician-simulator').parent / 'examples' / ('lesson_view' + EXT)
        coach = program(Path(os.environ.get('MAGICIAN_LESSON_VIEW', example))) if args.plans else None

        def call(op, **payload):
            print(json.dumps(dict(op=op, **payload)), file=proc.stdin, flush=True)
            out = json.loads(proc.stdout.readline())
            assert 'error' not in out, out
            return out

        try:
            for record in fixtures(call, coach):
                print(json.dumps(record, separators=(',', ':')))
        finally:
            proc.stdin.close()
            if coach is not None:
                coach.stdin.close()


if __name__ == '__main__':
    main()
