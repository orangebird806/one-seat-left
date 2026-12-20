"""Verify actual built-in room actions leave enough time for browser feedback."""
import json, os, socket, subprocess, tempfile, time, urllib.request
from pathlib import Path
from binaries import ROOT, binary, clean_env
with tempfile.TemporaryDirectory() as directory:
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0)); port = sock.getsockname()[1]
    base = f'http://127.0.0.1:{port}/api'
    def request(path, body=None, token=None):
        req = urllib.request.Request(base+path, data=None if body is None else json.dumps(body).encode(),
            headers={'Content-Type':'application/json', **({'Authorization':'Bearer '+token} if token else {})})
        with urllib.request.urlopen(req, timeout=5) as response: return json.load(response)
    exe = binary('magician-server')
    server = subprocess.Popen([str(exe)], cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        env=clean_env(DATA_DIR=directory, BIND_ADDR=f'127.0.0.1:{port}', WEB_DIR=str(ROOT/'web/dist')))
    try:
        for _ in range(100):
            try: request('/health'); break
            except OSError: time.sleep(.05)
        host = request('/rooms', dict(name='Pacing check',player_name='Observer',players=2,ai_count=2,
            participate=False,ai_driver='builtin',ai_difficulties=['expert','expert']))
        path = '/rooms/'+host['code']; token=host['token']
        state = request(path+'/state', token=token)
        request(path+'/start',dict(revision=state['revision'],first=0),token)
        last=time.monotonic(); sequence=0; intervals=[]; deadline=last+35
        while len(intervals)<4 and time.monotonic()<deadline:
            state=request(path+'/state',token=token); new=state['game']['sequence']
            if new!=sequence:
                now=time.monotonic(); assert new==sequence+1, 'Skipped action despite rapid polling'
                intervals.append(now-last); assert now-last>=2.4, intervals
                last=now; sequence=new
            time.sleep(.05)
        assert len(intervals)==4, 'AI did not advance'
        print('AI pacing passed: first action and next three actions each >=2.4 seconds; intervals:', [round(x,2) for x in intervals])
    finally:
        server.terminate(); server.wait(timeout=5)
