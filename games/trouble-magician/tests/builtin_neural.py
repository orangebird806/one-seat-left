"""Opt-in native NN expert, pinned room model, and calibrated hard difficulty."""
import json,os,socket,subprocess,tempfile,time,urllib.request
from pathlib import Path
from binaries import ROOT, binary, clean_env, seat_versions
EXE=binary('magician-server')
MODEL=ROOT/'models/nn-round2/nn-ppo-v3-064.json'
HARD=seat_versions()['2']['hard']
with tempfile.TemporaryDirectory(dir=ROOT/'target') as directory:
    with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
    base=f'http://127.0.0.1:{port}/api';server=None
    def http(path,body=None,token=None):
        req=urllib.request.Request(base+path,data=None if body is None else json.dumps(body).encode(),headers={'Content-Type':'application/json',**({'Authorization':'Bearer '+token} if token else {})})
        with urllib.request.urlopen(req,timeout=5) as response:return json.load(response)
    def launch(model):
        env=clean_env(DATA_DIR=directory,BIND_ADDR=f'127.0.0.1:{port}',WEB_DIR=str(ROOT/'web/dist'))
        if model:env['EXPERT_MODEL']=str(MODEL)
        p=subprocess.Popen([str(EXE)],env=env,cwd=ROOT,stdout=subprocess.DEVNULL)
        for _ in range(100):
            try:http('/health');return p
            except OSError:time.sleep(.05)
        p.terminate();p.wait(timeout=5);raise AssertionError('server startup failed')
    try:
        server=launch(True)
        h=http('/rooms',dict(name='NN wiring check',player_name='Observer',players=2,ai_count=2,participate=False,ai_driver='builtin',ai_difficulties=['hard','expert']))
        path='/rooms/'+h['code'];token=h['token'];state=http(path+'/state',token=token)
        state=http(path+'/start',dict(revision=state['revision'],first=0),token)
        state=http(path+'/state',token=token)
        assert [s['ai_version'] for s in state['seats']]==[HARD,'residual-nn-v1/nn-ppo-v3-064']
        deadline=time.monotonic()+40;restarted=False
        while time.monotonic()<deadline:
            state=http(path+'/state',token=token)
            assert 'hypotheses' not in json.dumps(state) and 'weight' not in json.dumps(state)
            if state['game']['sequence']>=2 and not restarted:
                server.terminate();server.wait(timeout=5);server=launch(False);restarted=True
            if state['game']['sequence']>=6:break
            time.sleep(.1)
        assert restarted and state['game']['sequence']>=6
        assert state['seats'][1]['ai_version']=='residual-nn-v1/nn-ppo-v3-064'
        print('Built-in neural check passed: calibrated hard, NN expert, no weight leakage, six valid moves, restart without model file configuration retains pinned NN')
    finally:
        if server:server.terminate();server.wait(timeout=5)
