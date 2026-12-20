"""Development-only sweep for behavioral confidence and next-cycle hazard. Never reads holdout."""
import concurrent.futures,datetime,json,pathlib,subprocess,sys
ROOT=pathlib.Path(__file__).resolve().parents[1]
EXE=pathlib.Path(sys.argv[1]).resolve()
OUT=ROOT/'reports/ai/round2'/('sweep-'+datetime.datetime.now().strftime('%H%M%S-%f'))
OUT.mkdir(parents=True)
base=dict(damage=.7,healing=1.,secret=1.,risk=.65,clear=1.,continuation=.8)
grid=[(.2,0.),(.4,0.),(.65,0.),(.8,0.),(.4,.15),(.65,.15),(.4,.5)]
def evaluate(item):
    index,(behavior,foresight)=item
    weights=dict(base,behavior=behavior,foresight=foresight)
    path=OUT/f'{index:02d}-weights.json';path.write_text(json.dumps(weights,indent=2),encoding='utf-8')
    results=[]
    for names,games,seed in [('strategist-v1,planner-v2',400,1040000),('strategist-v1,planner-v2,planner-v2,planner-v2',200,1050000),('strategist-v1,behavior-v1',400,1060000)]:
        results.append(json.loads(subprocess.check_output([str(EXE),'arena',names,str(games),'0',str(seed),str(path)],text=True,stderr=subprocess.DEVNULL)))
    score=(results[0]['policies'][0]['win_share']*2+results[1]['policies'][0]['win_share']*4+results[2]['policies'][0]['win_share']*2)/3
    result=dict(weights=weights,normalized_league_score=score,results=results)
    (OUT/f'{index:02d}-result.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
    print(index,round(score,5),weights,flush=True)
    return result
with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
    trials=list(pool.map(evaluate,enumerate(grid)))
best=max(trials,key=lambda t:t['normalized_league_score'])
(OUT/'summary.json').write_text(json.dumps(dict(best=best,trials=trials,scope='development selection only; independent validation and holdout required'),indent=2),encoding='utf-8')
print('Selection saved to',OUT,flush=True)
