"""Paired full-game counterfactual returns for approximate neural policy improvement.

Only public frames enter the network. Simulator rewards are labels, never features.
Each generation has new simulator seeds; development arenas never drive gradient updates.
"""
import os
os.environ['OPENBLAS_NUM_THREADS']='2'
os.environ['OMP_NUM_THREADS']='2'
import argparse, concurrent.futures, json, time
from pathlib import Path
import numpy as np
from bridge import Bridge, arrays, DEFAULT
from model import Model

def collect(job):
    out,worker,steps,seed,exe,players=job
    data={k:[] for k in ['x','base','mask','action','q','episode']};started=time.time()
    with Bridge(exe) as env:
        frames=env.call(op='init',envs=4,seed=seed,players=players,expert_only=True)['frames']
        for step in range(steps):
            targets=env.call(op='targets')['targets'];x,b,m,a=arrays(frames)
            for i,row in enumerate(targets):
                if row[a[i]] is not None:
                    for k,v in dict(x=x[i],base=b[i],mask=m[i],action=a[i],q=np.array(row,dtype='f4'),episode=frames[i]['episode']).items():data[k].append(v)
            # Fixed teacher behavior: no privileged branch outcome influences the actual played action.
            frames=env.call(op='step',actions=a.tolist())['frames']
            if (step+1)%16==0:print('worker',worker,'step',step+1,'/',steps,'seconds',round(time.time()-started),flush=True)
    path=Path(out)/f'worker-{worker}.npz'
    with path.open('xb') as f:np.savez_compressed(f,**{k:np.array(v) for k,v in data.items()})
    return path

def regression(model,x,base,mask,teacher,q):
    _,value,cache=model.forward(x,np.zeros_like(base),mask);h=cache[2]
    pred=h@model.p['wp'].T+model.p['bp'];ix=np.arange(len(x))
    target=np.where(mask,8*(q-q[ix,teacher,None]),0.)
    error=np.where(mask,pred-target,0.);normal=mask.sum(1).clip(1)[:,None]
    grad=2*error/(len(x)*64*normal)
    dv=(value-q[ix,teacher])/len(x)
    loss=float((np.square(error)/normal).sum()/len(x)/64+.5*np.square(value-q[ix,teacher]).mean())
    grads=model.backward(cache,grad,dv)
    return loss,grads

def main(args):
    out=Path(args.out);out.mkdir(parents=True,exist_ok=False)
    (out/'config.json').write_text(json.dumps(vars(args),indent=2))
    jobs=[(str(out),i,args.steps,args.seed+i*100000,str(args.exe),args.players) for i in range(args.workers)]
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:paths=list(pool.map(collect,jobs))
    paths+= [Path(p) for p in args.replay]
    rows=[]
    for path in paths:
        with np.load(path,allow_pickle=False) as d:rows.append({k:d[k].copy() for k in d.files})
    data={k:np.concatenate([d[k] for d in rows]) for k in rows[0]}
    # Entire episodes remain on one side of the diagnostic split within each worker.
    validation=np.concatenate([d['episode']%10==0 for d in rows]);train=np.flatnonzero(~validation);val=np.flatnonzero(validation)
    model,rng,_=Model.load(args.resume) if args.resume else (Model(args.seed),np.random.default_rng(args.seed),{})
    if not args.resume:
        model.p['wp'][:]=0;model.p['bp'][:]=0
    logs=[]
    for epoch in range(args.epochs):
        rng.shuffle(train)
        for start in range(0,len(train),512):
            ix=train[start:start+512];loss,g=regression(model,*(data[k][ix] for k in ['x','base','mask','action','q']));model.update(g,.001,max_norm=1.)
        validation_loss=regression(model,*(data[k][val] for k in ['x','base','mask','action','q']))[0]
        log=dict(epoch=epoch+1,states=len(train),validation_states=len(val),validation_loss=validation_loss);logs.append(log);print(json.dumps(log),flush=True)
        if (epoch+1)%5==0:
            for scale in [1.,.3,.1,.03]:
                model.prior_scale=scale;model.export(out/f'{args.prefix}-e{epoch+1:02d}-p{scale}.json',f'{args.prefix}-e{epoch+1:02d}-p{scale}')
            model.save(out/f'{args.prefix}-e{epoch+1:02d}.npz',rng,dict(algorithm='paired-return-regression',epoch=epoch+1,config=vars(args)))
    (out/'metrics.json').write_text(json.dumps(logs,indent=2))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--out',required=True);p.add_argument('--prefix',default='nn-pi-v1');p.add_argument('--resume');p.add_argument('--replay',nargs='*',default=[]);p.add_argument('--seed',type=int,default=10000000);p.add_argument('--workers',type=int,default=4);p.add_argument('--steps',type=int,default=256);p.add_argument('--epochs',type=int,default=20);p.add_argument('--players',type=int,nargs='+',default=[2,3,4,5]);p.add_argument('--exe',default=str(DEFAULT));main(p.parse_args())
