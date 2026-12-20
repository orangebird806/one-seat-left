"""Descriptive cross-opponent checks: candidate and baseline share deals and policy RNG seeds.

Intervals resample entire cyclic seat-rotation blocks. This is secondary evidence,
not a replacement for a preregistered promotion test.
"""
import os
os.environ['OPENBLAS_NUM_THREADS']='2'
import argparse,concurrent.futures,hashlib,json,subprocess
from pathlib import Path
import numpy as np
from bridge import DEFAULT

def main(a):
    out=Path(a.out);out.mkdir(parents=True,exist_ok=False)
    models=[a.candidate,a.baseline]
    config=dict(vars(a),role='secondary descriptive checks; no model selection',sha256={m:hashlib.sha256(Path(m).read_bytes()).hexdigest() for m in models})
    (out/'config.json').write_text(json.dumps(config,indent=2))
    def run(job):
        i,j=job;opp=a.opponents[i];model=models[j]
        result=subprocess.run([a.exe,'arena','nn:'+model+','+opp,str(a.games),'0',str(a.seed+i*100000)],env=dict(os.environ,ARENA_RECORD_BLOCKS='1'),stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,check=True)
        data=json.loads(result.stdout)
        (out/f'{i}-{j}.json').write_text(json.dumps(data,indent=2))
        print(opp,['candidate','baseline'][j],data['policies'][0]['win_share'],flush=True)
        return (i,j),data
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:results=dict(pool.map(run,[(i,j) for i in range(len(a.opponents)) for j in range(2)]))
    summaries=[]
    for i,opp in enumerate(a.opponents):
        candidate,baseline=[results[i,j] for j in range(2)]
        diff=np.array(candidate['rotation_block_win_shares'])[:,0]-np.array(baseline['rotation_block_win_shares'])[:,0]
        rng=np.random.default_rng(180317);samples=[]
        for _ in range(20):samples.extend(diff[rng.integers(0,len(diff),(250,len(diff)))].mean(1))
        summaries.append(dict(opponent=opp,games_per_policy=a.games,seed=a.seed+i*100000,candidate=candidate['policies'][0]['win_share'],baseline=baseline['policies'][0]['win_share'],paired_difference=float(diff.mean()),descriptive_ci95=np.quantile(samples,[.025,.975]).tolist()))
    (out/'summary.json').write_text(json.dumps(dict(config=config,comparisons=summaries),indent=2))
    print(json.dumps(summaries),flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--candidate',required=True);p.add_argument('--baseline',required=True);p.add_argument('--opponents',nargs='+',required=True);p.add_argument('--games',type=int,default=1000);p.add_argument('--seed',type=int,required=True);p.add_argument('--out',required=True);p.add_argument('--exe',default=str(DEFAULT));main(p.parse_args())
