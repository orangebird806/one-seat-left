"""Compare all ten frozen policies to the previously archived executable, including their memory."""
import json,os,pathlib,subprocess,zipfile
from binaries import ROOT, binary, EXT

NEW = binary("magician-ai")
if os.environ.get("MAGICIAN_BASELINE_DIR"):
    OLD = OLD2 = pathlib.Path(os.environ["MAGICIAN_BASELINE_DIR"]) / ("magician-ai" + EXT)
else:
    OLD = ROOT / "target/ai-frozen-regression.exe"
    OLD2 = ROOT / "target/ai-frozen-regression-r2.exe"
    for suffix, output in [("", OLD), ("-r2", OLD2)]:
        path = ROOT / f"releases/heuristic-ai-2026-11-07{suffix}.zip"
        if os.name != "nt" or not path.exists():
            raise RuntimeError("Set MAGICIAN_BASELINE_DIR to the previous local release")
        with zipfile.ZipFile(path) as archive:
            output.write_bytes(archive.read("bin/windows-x86_64-gnu/magician-ai.exe"))
def launch(path):return subprocess.Popen([str(path)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True,encoding='utf-8')
def call(p,cmd):
    p.stdin.write(json.dumps(cmd)+'\n');p.stdin.flush();result=json.loads(p.stdout.readline());assert 'error' not in result,result;return result
sim=launch(binary('magician-simulator'))
frames=[]
try:
    for n in range(2,6):
        frames.append(None)
        call(sim,dict(op='reset',players=n,seed=35000+n))
        for _ in range(30):
            frame=call(sim,dict(op='observe',seat=0));frames.append(frame)
            actor=frame['turn'];o=call(sim,dict(op='observe',seat=actor))
            if o['phase']=='finished':break
            legal=o['legal_actions']
            action=next((a for a in legal if a['type'] in ['stop','take_secret','next_round']),None)
            action=action or next(a for a in legal if a['type']=='cast' and a['spell']==8)
            call(sim,dict(op='step',seat=actor,action=action))
finally:
    sim.stdin.close();sim.wait(timeout=5)
count=0
original=['apprentice-v1','tactician-v1','planner-v1','planner-v2','rollout-v1','ismcts-v1','belief-search-v1']
for version in original+['behavior-v1','strategist-v1','planner-v3']:
    old,new=launch(OLD if version in original else OLD2),launch(NEW)
    try:
        for p in [old,new]:call(p,dict(op='reset',version=version,seed=4411,budget=2))
        for o in frames:
            if o is None:
                for p in [old,new]:call(p,dict(op='reset',version=version,seed=4411,budget=2))
                continue
            op='decide' if o['legal_actions'] else 'observe'
            a,b=[call(p,dict(op=op,observation=o)) for p in [old,new]]
            a.pop('elapsed_ms',None);b.pop('elapsed_ms',None)
            assert a==b,(version,o['round'],o['sequence'],a,b)
            if o['sequence']%9 == 1:
                snapshots = [call(p, dict(op='snapshot')) for p in (old,new)]
                assert snapshots[0] == snapshots[1], (version,o['round'],o['sequence'])
                call(new, dict(op='restore', agent=snapshots[0]))
            count+=1
    finally:
        for p in [old,new]:p.stdin.close();p.wait(timeout=5)
print('Frozen policy regression passed:',count,'observations/decisions across all ten versions')
