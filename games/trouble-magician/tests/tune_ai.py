"""Reproducible coordinate search. Training seeds only; holdout results are never read here."""
import json
import pathlib
import subprocess
import sys
import datetime

ROOT=pathlib.Path(__file__).resolve().parents[1]
EXE=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else ROOT/'target/x86_64-pc-windows-gnu/release/magician-ai.exe'
OUT=ROOT/'reports/ai/tuning-runs'/datetime.datetime.now().strftime('%Y%m%d-%H%M%S-%f')
OUT.mkdir(parents=True,exist_ok=True)
weights=dict(damage=1.,healing=1.,secret=1.,risk=1.,clear=1.,continuation=.8)
trials=[]
def evaluate(w):
    ident=len(trials)
    path=OUT/f'{ident:03d}-weights.json'
    path.write_text(json.dumps(w,indent=2),encoding='utf-8')
    results=[]
    for names,games,seed in [('planner-v2,tactician-v1',200,310000),('planner-v2,planner-v1',200,320000),('planner-v2,tactician-v1,tactician-v1,tactician-v1',200,330000)]:
        data=json.loads(subprocess.check_output([str(EXE),'arena',names,str(games),'0',str(seed),str(path)],stderr=subprocess.DEVNULL,text=True))
        results.append(data)
    score=sum(r['policies'][0]['win_share'] for r in results)/len(results)
    trials.append(dict(weights=dict(w),score=score,results=results))
    (OUT/'trials.json').write_text(json.dumps(trials,indent=2),encoding='utf-8')
    print(ident,round(score,4),w,flush=True)
    return score
best=evaluate(weights)
plateau=0
for epoch in range(3):
    previous=best
    for field,options in [('continuation',[.55,.8,1.]),('risk',[.65,1.,1.5]),('damage',[.7,1.,1.5]),('healing',[.7,1.,1.4]),('secret',[.7,1.,1.4]),('clear',[.7,1.,1.4])]:
        candidates=[]
        for value in options:
            if value==weights[field]:continue
            trial=dict(weights,**{field:value})
            # Identical configuration/seed suite has identical outcomes; reuse it.
            existing=next((t for t in trials if t['weights']==trial),None)
            score=existing['score'] if existing else evaluate(trial)
            candidates.append((score,trial))
        score,trial=max(candidates,key=lambda v:v[0])
        if score>best+.002:
            best,weights=score,trial
    gain=best-previous
    plateau=plateau+1 if gain<.01 else 0
    print('epoch',epoch,'gain',round(gain,5),'best',round(best,5),flush=True)
    if plateau>=2:break
(OUT/'champion-weights.json').write_text(json.dumps(weights,indent=2),encoding='utf-8')
(OUT/'summary.json').write_text(json.dumps(dict(training_score=best,weights=weights,trials=len(trials),small_gain_rounds=plateau,scope='finite coordinate grid; not proof of global optimality'),indent=2),encoding='utf-8')
