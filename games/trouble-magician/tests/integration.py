"""Real-process HTTP, built-in AI, and simulator JSONL contract tests."""
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.request
import urllib.error

from binaries import ROOT, binary, clean_env, seat_versions


def main():
    versions = seat_versions()["2"]
    with tempfile.TemporaryDirectory() as directory:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        base = f'http://127.0.0.1:{port}/api'
        env = clean_env(DATA_DIR=directory, BIND_ADDR=f'127.0.0.1:{port}', WEB_DIR=str(ROOT/'web/dist'))
        def launch():
            p = subprocess.Popen([binary('magician-server')], env=env, cwd=ROOT, stdout=subprocess.DEVNULL)
            for _ in range(100):
                try:
                    request('/health')
                    return p
                except (OSError, urllib.error.URLError):
                    time.sleep(.05)
            p.terminate()
            raise RuntimeError('Server did not become healthy')
        def request(path, body=None, token=None, expected=200):
            data = None if body is None else json.dumps(body).encode()
            headers = {'Content-Type': 'application/json'}
            if token:
                headers['Authorization'] = 'Bearer ' + token
            req = urllib.request.Request(base+path, data=data, headers=headers)
            try:
                response = urllib.request.urlopen(req)
            except urllib.error.HTTPError as error:
                response = error
            assert response.code == expected, (path, response.code, response.read().decode())
            return json.load(response)
        def create(players, ai_count, participate):
            return request('/rooms', dict(name='Contract test',player_name='Host',players=players,ai_count=ai_count,participate=participate,ai_difficulties=(['easy','normal','hard','expert','easy'][:ai_count])))
        p = launch()
        try:
            request('/rooms',dict(name='bad',player_name='x',players=2,ai_count=2,participate=True),expected=400)
            host = create(2,0,True)
            request('/rooms',dict(name='bad',player_name='x',players=2,ai_count=1,participate=True,ai_difficulties=['unknown']),expected=422)
            path = '/rooms/' + host['code']
            guest = request(path+'/join',{'name':'Guest'})
            def state(token=host['token']): return request(path+'/state',token=token)
            request(path+'/state',expected=401)
            request(path+'/agents',token=guest['token'],expected=403)
            request(path+'/start',{'revision':1,'first':0},guest['token'],403)
            r = request(path+'/start',{'revision':state()['revision'],'first':0},host['token'])
            assert r['game']['players'][0]['hand'] is None
            assert len(r['game']['players'][1]['hand']) == 5
            assert 'rng' not in json.dumps(r) and 'secret_pool' not in json.dumps(r)
            request(path+'/actions',{'revision':r['revision']-1,'action':{'type':'cast','spell':8}},host['token'],409)
            request(path+'/actions',{'revision':r['revision'],'action':{'type':'stop'}},host['token'],400)
            request(path+'/actions',{'revision':r['revision'],'action':{'type':'cast','spell':8}},guest['token'],400)
            # Fixed integration driver, uses the same published action contract for each seat.
            turns = 0
            saw_round_end = False
            tokens = [host['token'],guest['token']]
            while r['game']['phase'] != 'finished':
                turns += 1
                assert turns < 20000
                seat = r['game']['turn']
                r = state(tokens[seat])
                legal = r['game']['legal_actions']
                action = next((a for a in legal if a['type'] in ['stop','take_secret','next_round']), None)
                if action is None:
                    casts = [a for a in legal if a['type']=='cast']
                    action = casts[turns % len(casts)]
                r = request(path+'/actions',{'revision':r['revision'],'action':action},tokens[seat])
                if not saw_round_end and r['game']['phase'] == 'round_end':
                    host_round = state()
                    assert host_round['game']['players'][0]['hand'] is not None
                    saw_round_end = True
            assert saw_round_end
            assert r['game']['winners']
            assert r['game']['phase'] == 'finished'
            assert r['game']['viewer'] is not None
            assert r['game']['players'][r['game']['viewer']]['hand'] is not None
            saved = state()
            assert saved['game']['players'][0]['hand'] is not None
            p.terminate();p.wait(timeout=5)
            p = launch()
            assert state() == saved, 'Room did not survive process restart'
            for n in range(2,6):
                h = create(n,n,False)
                b = '/rooms/'+h['code']
                agents = request(b+'/agents',token=h['token'])['agents']
                assert len(agents)==n
                before = request(b+'/state',token=h['token'])
                request(b+'/start',{'revision':before['revision'],'first':0},h['token'],400)
                for agent in agents:
                    request(b+'/ready',{},agent['token'],400)
                    wrong = 'expert' if agent['difficulty'] != 'expert' else 'easy'
                    request(b+'/ready',{'difficulty':wrong},agent['token'],400)
                    request(b+'/ready',{'difficulty':agent['difficulty']},agent['token'])
                before = request(b+'/state',token=h['token'])
                changed = request(b+'/agents/config',{'revision':before['revision'],'seat':0,'difficulty':'hard'},h['token'])
                assert not changed['seats'][0]['ready']
                request(b+'/start',{'revision':changed['revision'],'first':0},h['token'],400)
                request(b+'/ready',{'difficulty':'hard'},agents[0]['token'])
                before = request(b+'/state',token=h['token'])
                observed = request(b+'/start',{'revision':before['revision'],'first':0},h['token'])
                assert observed['seat'] is None
                assert all(player['hand'] is None and player['secrets'] is None for player in observed['game']['players'])
                request(b+'/actions',{'revision':observed['revision'],'action':{'type':'cast','spell':8}},h['token'],400)
                for agent in agents:
                    v = request(b+'/state',token=agent['token'])
                    assert v['game']['players'][agent['seat']]['hand'] is None
            builtin=request('/rooms',dict(name='Builtin AI contract',player_name='Observer',players=2,ai_count=2,participate=False,ai_difficulties=['hard','expert'],ai_driver='builtin'))
            b='/rooms/'+builtin['code']
            observed=request(b+'/state',token=builtin['token'])
            assert all(s['ready'] for s in observed['seats'])
            started=request(b+'/start',{'revision':observed['revision'],'first':0},builtin['token'])
            assert [s['ai_version'] for s in started['seats']]==[versions['hard'],versions['expert']]
            deadline=time.monotonic()+600 # Human-readable built-in AI animations deliberately pace moves.
            restarted=False
            while time.monotonic()<deadline:
                observed=request(b+'/state',token=builtin['token'])
                assert all(x['hand'] is not None and x['secrets'] is None for x in observed['game']['players'])
                assert not any(k in json.dumps(observed) for k in ['hypotheses','weights','by_hand','pending','insight'])
                if observed['game']['sequence']>=3 and not restarted:
                    p.terminate();p.wait(timeout=5);p=launch();restarted=True
                if observed['game']['phase']=='finished':break
                time.sleep(.1)
            assert observed['game']['phase']=='finished','Built-in AI game stalled'
            assert observed['game']['winners'] and restarted
            assert [s['ai_version'] for s in observed['seats']]==[versions['hard'],versions['expert']]
            print(f'HTTP contracts passed: multiplayer, complete matches, difficulty, privacy, built-in AI, AI memory restart and automatic round advancement')
        finally:
            p.terminate();p.wait(timeout=5)
    sim = subprocess.Popen([binary('magician-simulator')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf-8')
    def command(c):
        sim.stdin.write(json.dumps(c)+'\n');sim.stdin.flush()
        return json.loads(sim.stdout.readline())
    try:
        assert command({'op':'reset','players':5,'seed':123})['ok']
        snapshot = command({'op':'snapshot'})
        initial = command({'op':'observe','seat':0})
        assert initial['players'][0]['hand'] is None
        assert command({'op':'step','seat':0,'action':{'type':'cast','spell':8}})['ok']
        assert command({'op':'restore','state':snapshot})['ok']
        assert command({'op':'observe','seat':0}) == initial
        assert 'error' in command({'op':'step','seat':99,'action':{'type':'stop'}})
        print('JSONL contracts passed: reset, observe, step, snapshot/restore, invalid actions')
    finally:
        sim.stdin.close();sim.wait(timeout=5)

if __name__=='__main__':
    main()
