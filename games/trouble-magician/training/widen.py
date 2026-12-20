"""Expand a frozen tanh MLP while preserving its function up to float rounding.

Duplicate neurons, divide outgoing weights by multiplicity, and use zero-sum
outgoing noise to break gradient symmetry without changing the initial policy.
"""
import argparse,hashlib,json
from pathlib import Path
import numpy as np
from model import Model

def widen(source,seed=4100123,noise=.001):
    if 'cw1' in source.p or 'wg' in source.p:raise ValueError('Widening split-critic models requires an explicit two-tower transform')
    h1,h2=len(source.p['b1']),len(source.p['b2']);assert h1*2<=512 and h2*2<=512
    m=Model(seed,(h1*2,h2*2));m.prior_scale=source.prior_scale;m.temperature=source.temperature
    m.p['w1']=np.tile(source.p['w1'],(2,1));m.p['b1']=np.tile(source.p['b1'],2)
    m.p['w2']=np.tile(source.p['w2'],(2,2))/2;m.p['b2']=np.tile(source.p['b2'],2)
    for w in ['wp','wv']:m.p[w]=np.tile(source.p[w],(1,2))/2
    for b in ['bp','bv']:m.p[b]=source.p[b].copy()
    rng=np.random.default_rng(seed)
    for name,width in [('w2',h1),('wp',h2),('wv',h2)]:
        delta=rng.normal(0,noise,m.p[name][:,:width].shape).astype('f4')
        m.p[name][:,:width]+=delta;m.p[name][:,width:]-=delta
    m.m={k:np.zeros_like(v) for k,v in m.p.items()};m.v={k:np.zeros_like(v) for k,v in m.p.items()};m.t=0
    return m

def main(a):
    out=Path(a.out);out.mkdir(parents=True,exist_ok=False);old,rng,metadata=Model.load(a.source);new=widen(old,a.seed)
    probe=np.random.default_rng(713);x=probe.random((512,256),dtype='f4');base=probe.normal(0,2,(512,14)).astype('f4');mask=np.ones_like(base,bool)
    p,v,_=old.forward(x,base,mask);p2,v2,_=new.forward(x,base,mask)
    np.testing.assert_allclose(p,p2,atol=3e-5);np.testing.assert_allclose(v,v2,atol=3e-5)
    info=dict(stage='function-preserving-widen',source=a.source,source_sha256=hashlib.sha256(Path(a.source).read_bytes()).hexdigest(),iteration=0,total_steps=metadata.get('total_steps',0),seed=a.seed,source_widths=[len(old.p['b1']),len(old.p['b2'])],widths=[len(new.p['b1']),len(new.p['b2'])],probe_probability_error=float(np.max(np.abs(p-p2))))
    new.export(out/(a.id+'.json'),a.id);new.save(out/(a.id+'.npz'),rng,info);(out/'transform.json').write_text(json.dumps(info,indent=2));print(json.dumps(info),flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--source',required=True);p.add_argument('--out',required=True);p.add_argument('--id',required=True);p.add_argument('--seed',type=int,default=4100123);main(p.parse_args())
