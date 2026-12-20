"""Bounded, checkpointed behavioral cloning + PPO league self-play. No hidden-state features."""
import os
os.environ['OPENBLAS_NUM_THREADS']='2'
os.environ['OMP_NUM_THREADS']='2'
import argparse,datetime,json,time,hashlib,sys
from pathlib import Path
import numpy as np
from model import Model,softmax
from bridge import Bridge,arrays,DEFAULT

def collect_teacher(out,steps,envs,seed,exe):
    started=time.time();xs=[];bs=[];ms=[];acts=[];returns=[];pending=[[] for _ in range(envs)]
    with Bridge(exe) as bridge:
        frames=bridge.call(op='init',envs=envs,seed=seed,players=[2,3,4,5],opponent_fraction=0.)['frames']
        for step in range(steps):
            x,b,m,a=arrays(frames);xs.append(x);bs.append(b);ms.append(m);acts.append(a)
            for i in range(envs):pending[i].append((step,i,frames[i]['potential']))
            result=bridge.call(op='step',actions=a.tolist());returns.append(np.full(envs,np.nan,'f4'))
            for i,done in enumerate(result['done']):
                if done:
                    episode=next(c for c in result['completed'] if c['episode']==frames[i]['episode']);reward=episode['win']-1./episode['players']
                    for s,j,phi in pending[i]:returns[s][j]=reward-phi
                    pending[i]=[]
            frames=result['frames']
            if (step+1)%256==0:print('teacher',step+1,'/',steps,'seconds',round(time.time()-started,1),flush=True)
    x=np.concatenate(xs);b=np.concatenate(bs);m=np.concatenate(ms);a=np.concatenate(acts);r=np.concatenate(returns);valid=np.isfinite(r)
    # Split by whole training stream chunks later; never use these rows for promotion holdout.
    np.savez_compressed(out,x=x[valid],base=b[valid],mask=m[valid],action=a[valid],returns=r[valid])
    print('Teacher dataset:',int(valid.sum()),'states, seconds',round(time.time()-started,2),flush=True)

def gae(rewards,dones,values,last_value,gamma=1.,lam=.95):
    adv=np.zeros_like(rewards);last=np.zeros(rewards.shape[1],dtype='f4')
    for t in reversed(range(len(rewards))):
        next_value=last_value if t==len(rewards)-1 else values[t+1];live=1.-dones[t]
        delta=rewards[t]+gamma*next_value*live-values[t];last=delta+gamma*lam*live*last;adv[t]=last
    return adv,adv+values

def run(args):
    out=Path(args.out);out.mkdir(parents=True,exist_ok=False);rng=np.random.default_rng(args.seed);model=Model(args.seed,separate_critic=args.separate_critic,gated_prior=args.gated_prior)
    config=vars(args).copy();config['numpy']=np.__version__;config['opponent_mix_version']='query-runtime';config['algorithm']='residual actor/critic; behavioral cloning, then PPO with shaped terminal win reward and frozen opponent league'
    with Bridge(args.exe) as probe:
        try:config['environment']=probe.call(op='info')
        except ValueError:config['environment']={'opponent_mix':'legacy-coupled-v1'}
    config['opponent_mix_version']=config['environment']['opponent_mix']
    config['environment_sha256']=hashlib.sha256(Path(args.exe).read_bytes()).hexdigest()
    config['python']=sys.version
    config['source_hashes']={name:hashlib.sha256((Path(__file__).parent/name).read_bytes()).hexdigest() for name in ['train.py','model.py','bridge.py']}
    sources=out/'sources';sources.mkdir()
    for name in ['train.py','model.py','bridge.py']:(sources/name).write_bytes((Path(__file__).parent/name).read_bytes())
    (out/'config.json').write_text(json.dumps(config,indent=2),encoding='utf-8');logs=[];start_iteration=0
    if args.resume:
        model,rng,metadata=Model.load(args.resume);start_iteration=metadata.get('iteration',0)
        if args.actor_shrink!=1. or args.reset_optimizer:
            model.p['wp']*=args.actor_shrink;model.p['bp']*=args.actor_shrink
            model.m={k:np.zeros_like(v) for k,v in model.p.items()};model.v={k:np.zeros_like(v) for k,v in model.p.items()};model.t=0
        if args.separate_critic:model.split_critic()
        if args.gated_prior:model.enable_gate()
        print('Resuming checkpoint',args.resume,'at iteration',start_iteration,'actor scale',args.actor_shrink,flush=True)
    else:
        datafile=out/'teacher.npz';collect_teacher(datafile,args.teacher_steps,args.envs,args.seed,args.exe)
        with np.load(datafile,allow_pickle=False) as d:dataset={k:d[k] for k in d.files}
        n=len(dataset['x']);cut=int(n*.9);indices=np.arange(cut)
        for epoch in range(args.bc_epochs):
            rng.shuffle(indices)
            for start in range(0,cut,args.batch):
                ix=indices[start:start+args.batch];metrics,g=model.loss(dataset['x'][ix],dataset['base'][ix],dataset['mask'][ix],dataset['action'][ix],dataset['returns'][ix],entropy=0.,vf=1.)
                model.update(g,args.lr)
            p,v,_=model.forward(dataset['x'][cut:],dataset['base'][cut:],dataset['mask'][cut:]);agreement=float((p.argmax(1)==dataset['action'][cut:]).mean())
            log=dict(stage='bc',epoch=epoch+1,agreement=agreement,value_mse=float(np.square(v-dataset['returns'][cut:]).mean()));logs.append(log);print(json.dumps(log),flush=True)
        del dataset
    base_steps=start_iteration*args.horizon*args.envs
    if args.resume:
        old=metadata.get('config',{});base_steps=metadata.get('total_steps',start_iteration*old.get('horizon',args.horizon)*old.get('envs',args.envs))
    if not 0 < args.temperature <= 4:raise ValueError('temperature must be in (0,4]')
    model.temperature=args.temperature
    if args.prior_scale is not None:model.prior_scale=args.prior_scale
    warm_id='nn-bc-v1' if not args.resume else args.model_prefix+'-warm'
    model.export(out/'bc.json',warm_id);model.save(out/'bc.npz',rng,dict(stage='warm-restart' if args.resume else 'bc',iteration=start_iteration,config=config))
    with Bridge(args.exe) as bridge:
        frames=bridge.call(op='load',path=str(Path(args.resume_env).resolve()))['frames'] if args.resume_env else bridge.call(op='init',envs=args.envs,seed=args.seed+100000,players=args.players,opponent_fraction=args.opponent_fraction,expert_only=args.expert_only)['frames']
        if len(frames)!=args.envs:raise ValueError('Resume batch size mismatch')
        bridge.call(op='opponent',path=str((out/'bc.json').resolve()))
        if args.league:bridge.call(op='league',paths=[str(Path(p).resolve()) for p in args.league]+[str((out/'bc.json').resolve())])
        started=time.time();completed_total=0;neural_total=0
        for iteration in range(start_iteration,args.iterations):
            storage={k:[] for k in ['x','base','mask','action','logp','value','reward','done']};completed=[]
            for step in range(args.horizon):
                x,b,m,_=arrays(frames);p,v,_=model.forward(x,b,m)
                cdf=np.cumsum(p,axis=1,dtype='f8');actions=(rng.random((len(p),1))*cdf[:,-1:]>cdf).sum(1).clip(0,13).astype('i8')
                result=bridge.call(op='step',actions=actions.tolist())
                for k,value in dict(x=x,base=b,mask=m,action=actions,logp=np.log(np.maximum(p[np.arange(len(p)),actions],1e-30)),value=v,reward=np.array(result['reward'],dtype='f4'),done=np.array(result['done'],dtype='f4')).items():storage[k].append(value)
                frames=result['frames'];completed.extend(result['completed'])
            x,b,m,_=arrays(frames);_,last,_=model.forward(x,b,m)
            rewards=np.array(storage['reward']);dones=np.array(storage['done']);values=np.array(storage['value']);adv,ret=gae(rewards,dones,values,last)
            flat={k:np.concatenate(v) for k,v in storage.items()};adv=adv.reshape(-1);ret=ret.reshape(-1);adv=(adv-adv.mean())/(adv.std()+1e-8)
            teacher=softmax(flat['base'],flat['mask']);metrics=None
            for epoch in range(args.ppo_epochs):
                order=rng.permutation(len(adv));stop=False
                for start in range(0,len(order),args.batch):
                    ix=order[start:start+args.batch];metrics,g=model.loss(flat['x'][ix],flat['base'][ix],flat['mask'][ix],flat['action'][ix],ret[ix],oldlog=flat['logp'][ix],advantages=adv[ix],teacher=teacher[ix],anchor=args.anchor,entropy=args.entropy)
                    model.update(g,args.lr*.5)
                    if metrics['kl']>.035:stop=True;break
                if stop:break
            completed_total+=len(completed);neural_total+=sum(c['neural_opponents']>0 for c in completed);ident=f'{args.model_prefix}-{iteration+1:03d}';path=out/(ident+'.json');model.export(path,ident);model.save(out/(ident+'.npz'),rng,dict(iteration=iteration+1,total_steps=base_steps+(iteration+1-start_iteration)*args.horizon*args.envs,config=config))
            # Frozen snapshots, not a continuously changing opponent inside a rollout.
            if (iteration+1)%2==0:
                bridge.call(op='opponent',path=str(path.resolve()))
                if args.league:bridge.call(op='league',paths=[str(Path(p).resolve()) for p in args.league]+[str(path.resolve())])
            if (iteration+1)%args.snapshot_every==0 or iteration+1==args.iterations:bridge.call(op='save',path=str((out/(ident+'-env.json')).resolve()))
            groups={}
            for c in completed:groups.setdefault(str(c['players']),[]).append(c['win'])
            log=dict(stage='ppo',iteration=iteration+1,steps=base_steps+(iteration+1-start_iteration)*args.horizon*args.envs,episodes=completed_total,neural_opponent_episodes=neural_total,training_win_share={k:float(np.mean(v)) for k,v in groups.items()},seconds=time.time()-started,**(metrics or {}));logs.append(log)
            (out/'metrics.json').write_text(json.dumps(logs,indent=2),encoding='utf-8');print(json.dumps(log),flush=True)
    print('Run finished:',out,flush=True)
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--out',required=True);p.add_argument('--resume');p.add_argument('--resume-env');p.add_argument('--actor-shrink',type=float,default=1.);p.add_argument('--model-prefix',default='nn-ppo-v1');p.add_argument('--exe',default=str(DEFAULT));p.add_argument('--seed',type=int,default=4100000);p.add_argument('--envs',type=int,default=24);p.add_argument('--teacher-steps',type=int,default=2048);p.add_argument('--bc-epochs',type=int,default=5);p.add_argument('--iterations',type=int,default=12);p.add_argument('--horizon',type=int,default=512);p.add_argument('--ppo-epochs',type=int,default=4);p.add_argument('--batch',type=int,default=512);p.add_argument('--lr',type=float,default=.0003);p.add_argument('--anchor',type=float,default=.015);p.add_argument('--entropy',type=float,default=.003);p.add_argument('--players',type=int,nargs='+',default=[2,3,4,5]);p.add_argument('--opponent-fraction',type=float,default=.5);p.add_argument('--expert-only',action='store_true');p.add_argument('--temperature',type=float,default=1.);p.add_argument('--prior-scale',type=float);p.add_argument('--snapshot-every',type=int,default=1);p.add_argument('--league',nargs='*',default=[]);p.add_argument('--reset-optimizer',action='store_true');p.add_argument('--separate-critic',action='store_true');p.add_argument('--gated-prior',action='store_true');run(p.parse_args())
