"""Real external NN room clients, JSONL model snapshots, and public information boundaries."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

from binaries import ROOT, binary
MODEL = ROOT / 'models/nn-round1/nn-ppo-v2-020.json'


def main():
    with tempfile.TemporaryDirectory() as directory:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        url = f'http://127.0.0.1:{port}'

        def http(path, body=None, token=None):
            headers = {'Content-Type': 'application/json'}
            if token:
                headers['Authorization'] = 'Bearer ' + token
            req = urllib.request.Request(url + '/api' + path,
                data=None if body is None else json.dumps(body).encode(), headers=headers)
            with urllib.request.urlopen(req, timeout=10) as response:
                return json.load(response)

        server = subprocess.Popen([str(binary('magician-server'))], cwd=ROOT,
            env=dict(os.environ, DATA_DIR=directory, BIND_ADDR=f'127.0.0.1:{port}', WEB_DIR=str(ROOT / 'web/dist')),
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        clients = []
        outputs = []
        try:
            for _ in range(100):
                try:
                    http('/health')
                    break
                except OSError:
                    time.sleep(.05)
            else:
                raise AssertionError('Temporary server did not start')
            host = http('/rooms', dict(name='Neural integration', player_name='Observer',
                players=2, ai_count=2, participate=False, ai_driver='external', ai_difficulties=['expert', 'expert']))
            path = '/rooms/' + host['code']
            agents = http(path + '/agents', token=host['token'])['agents']
            for i, agent in enumerate(agents):
                output = open(Path(directory) / f'client-{i}.log', 'w+', encoding='utf-8')
                outputs.append(output)
                clients.append(subprocess.Popen([sys.executable, str(ROOT / 'training/serve_room.py'),
                    '--url', url, '--room', host['code'], '--model', str(MODEL),
                    '--exe', str(binary('magician-ai')), '--seed', str(100 + i)], cwd=ROOT,
                    env=dict(os.environ, MAGICIAN_BOT_TOKEN=agent['token']), stdout=output, stderr=output))
            deadline = time.monotonic() + 100
            while True:
                state = http(path + '/state', token=host['token'])
                assert time.monotonic() < deadline, 'External clients did not become ready'
                assert all(c.poll() is None for c in clients), 'External client failed'
                if all(s['ready'] for s in state['seats']):
                    break
                time.sleep(.05)
            state = http(path + '/start', dict(revision=state['revision'], first=0), host['token'])

            # Use a fixed seat's initial public view for an independent, race-free JSONL check.
            simulator = subprocess.Popen([str(binary('magician-simulator'))], stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, text=True, encoding='utf-8')
            try:
                simulator.stdin.write(json.dumps(dict(op='reset', players=2, seed=481)) + '\n')
                simulator.stdin.flush(); json.loads(simulator.stdout.readline())
                simulator.stdin.write(json.dumps(dict(op='observe', seat=0)) + '\n')
                simulator.stdin.flush(); observation = json.loads(simulator.stdout.readline())
            finally:
                simulator.stdin.close(); simulator.wait(timeout=5); simulator.stdout.close()
            ai = subprocess.Popen([str(binary('magician-ai'))], stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, text=True, encoding='utf-8')
            def call(command):
                ai.stdin.write(json.dumps(command) + '\n')
                ai.stdin.flush()
                result = json.loads(ai.stdout.readline())
                assert 'error' not in result, result
                return result
            try:
                call(dict(op='load_network', path=str(MODEL), seed=18))
                call(dict(op='observe', observation=observation))
                snapshot = call(dict(op='snapshot_network'))
                first = call(dict(op='decide', observation=observation))
                call(dict(op='restore_network', **snapshot))
                restored = call(dict(op='decide', observation=observation))
                first.pop('elapsed_ms'); restored.pop('elapsed_ms')
                assert first == restored
                assert first['version'] == 'residual-nn-v1/nn-ppo-v2-020'
                assert first['action'] in observation['legal_actions']
                call(dict(op='reset', version='planner-v3', seed=18, budget=5))
                assert call(dict(op='decide', observation=observation))['version'] == 'planner-v3'
            finally:
                ai.stdin.close(); ai.wait(timeout=5); ai.stdout.close()
            while time.monotonic() < deadline:
                state = http(path + '/state', token=host['token'])
                assert state['seat'] is None
                assert all(p['hand'] is None and p['secrets'] is None for p in state['game']['players'])
                assert 'hypotheses' not in json.dumps(state) and 'weights' not in json.dumps(state)
                if state['game']['phase'] == 'finished':
                    break
                assert all(c.poll() is None for c in clients), 'Client stopped before completion'
                time.sleep(.05)
            assert state['game']['phase'] == 'finished' and state['game']['winners']
            for client in clients:
                assert client.wait(timeout=5) == 0
            print('Neural integration passed: two real external clients, complete room match, model snapshot/restore, legacy reset, spectator privacy')
        finally:
            for client in clients:
                if client.poll() is None:
                    client.terminate()
                client.wait(timeout=5)
            for output in outputs:
                output.seek(0)
                log = output.read()
                output.close()
                if 'Traceback' in log:
                    print(log)
            server.terminate(); server.wait(timeout=5)


if __name__ == '__main__':
    main()
