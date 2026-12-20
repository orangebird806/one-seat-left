"""Paired-seat arena shards with disjoint deal seeds, combined block bootstrap."""
import os
os.environ['OPENBLAS_NUM_THREADS']='2'
import argparse,concurrent.futures,hashlib,json,subprocess,time
from pathlib import Path
import numpy as np
from bridge import DEFAULT

def evaluate(model,opponents,games,seed,shards,exe,workers):
    n=1+len(opponents)
    if games%(shards*n):raise ValueError('games must be divisible by shards * player count')
    size=games//shards;started=time.monotonic()
    def run(i):
        start=seed+i*(size//n)
        r=subprocess.run([str(exe),'arena',','.join(['nn:'+str(model)]+opponents),str(size),'0',str(start)],env=dict(os.environ,ARENA_RECORD_BLOCKS='1'),stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,check=True)
        return json.loads(r.stdout)
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as pool:results=list(pool.map(run,range(shards)))
    blocks=np.concatenate([np.array(r['rotation_block_win_shares']) for r in results]);rng=np.random.default_rng(971883);samples=[]
    for _ in range(20):samples.append(blocks[rng.integers(0,len(blocks),(250,len(blocks)))].mean(1))
    ci=np.quantile(np.concatenate(samples),[.025,.975],axis=0)
    policies=[]
    for i in range(n):
        rows=[r['policies'][i] for r in results];decisions=sum(r['decisions'] for r in rows)
        policies.append(dict(version=rows[0]['version'],wins=sum(r['wins'] for r in rows),win_share=sum(r['wins'] for r in rows)/games,paired_bootstrap_ci95=ci[:,i].tolist(),mean_decision_ms=sum(r['mean_decision_ms']*r['decisions'] for r in rows)/max(1,decisions),decisions=decisions,teacher_overrides=sum(r['teacher_overrides'] for r in rows)))
    return dict(games=games,seed=seed,shards=shards,protocol='cyclic seat rotation within independent shards; disjoint contiguous deal seed ranges; whole-block bootstrap; per-shard independent policy RNG seeds',candidate_sha256=hashlib.sha256(Path(model).read_bytes()).hexdigest(),policies=policies,rotation_block_win_shares=blocks.tolist(),seconds=time.monotonic()-started,shard_results=results)

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--model',required=True);p.add_argument('--opponents',required=True);p.add_argument('--out',required=True);p.add_argument('--games',type=int,default=400);p.add_argument('--seed',type=int,default=51000000);p.add_argument('--shards',type=int,default=4);p.add_argument('--workers',type=int,default=4);p.add_argument('--exe',default=str(DEFAULT));a=p.parse_args()
    path=Path(a.out);path.parent.mkdir(parents=True,exist_ok=True)
    if path.exists():raise SystemExit('Choose a new report path')
    result=evaluate(a.model,a.opponents.split(','),a.games,a.seed,a.shards,a.exe,a.workers)
    with path.open('x',encoding='utf-8') as f:json.dump(result,f,indent=2)
    print(result['policies'][0],flush=True)
