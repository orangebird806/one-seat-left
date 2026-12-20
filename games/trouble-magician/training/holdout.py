"""Execute preregistered, hash-pinned policy tests with familywise paired-block intervals."""
import os
os.environ['OPENBLAS_NUM_THREADS']='2'
import argparse,concurrent.futures,hashlib,json,subprocess
from pathlib import Path
import numpy as np
p=argparse.ArgumentParser();p.add_argument('--selection',required=True);p.add_argument('--out',required=True);p.add_argument('--exe',default='target/nn-holdout-build/x86_64-pc-windows-gnu/release/magician-ai.exe');a=p.parse_args()
selection=json.loads(Path(a.selection).read_text(encoding='utf-8'));out=Path(a.out);out.mkdir(parents=True,exist_ok=False)
family_size=int(selection.get('family_size',4))
assert family_size >= len(selection['tests']) > 0
def run(test):
    model=Path(test['model']);assert hashlib.sha256(model.read_bytes()).hexdigest()==test['sha256']
    policies=['nn:'+str(model)]+test['opponents']
    result=subprocess.run([a.exe,'arena',','.join(policies),str(test['games']),'0',str(test['seed'])],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,check=True,text=True,env=dict(os.environ,ARENA_RECORD_BLOCKS='1'))
    data=json.loads(result.stdout);blocks=np.array(data['rotation_block_win_shares'])[:,0];rng=np.random.default_rng(19871511);samples=[]
    for _ in range(20):samples.extend(blocks[rng.integers(0,len(blocks),size=(500,len(blocks)))].mean(1))
    ci=np.quantile(samples,[.05/(2*family_size),1-.05/(2*family_size)]).tolist()
    data['candidate_sha256']=test['sha256'];data['familywise_ci95']=ci;data['family_size']=family_size;data['gate_passed']=bool(ci[0]>1/len(policies));data['selection']=str(Path(a.selection))
    with (out/(test['name']+'.json')).open('x',encoding='utf-8') as f:json.dump(data,f,indent=2)
    print(test['name'],data['policies'][0]['win_share'],'familywise CI',ci,'passed',data['gate_passed'],flush=True)
with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:list(pool.map(run,selection['tests']))
