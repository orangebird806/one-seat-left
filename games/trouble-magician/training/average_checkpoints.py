"""Freeze a new parameter-average candidate from aligned checkpoints of one run."""
import argparse,json
from pathlib import Path
import numpy as np
from model import Model
p=argparse.ArgumentParser();p.add_argument('--out',required=True);p.add_argument('--id',required=True);p.add_argument('checkpoints',nargs='+');a=p.parse_args()
out=Path(a.out);out.mkdir(parents=True,exist_ok=True)
if (out/(a.id+'.json')).exists() or (out/(a.id+'.npz')).exists():raise SystemExit('Choose a new ID')
loaded=[Model.load(path)[0] for path in a.checkpoints];m=loaded[0]
for other in loaded:
    assert other.prior_scale==m.prior_scale
    assert all(other.p[k].shape==m.p[k].shape for k in m.p)
m.p={k:np.mean(np.stack([model.p[k] for model in loaded]),axis=0).astype('f4') for k in m.p}
m.m={k:np.zeros_like(v) for k,v in m.p.items()};m.v={k:np.zeros_like(v) for k,v in m.p.items()};m.t=0
m.export(out/(a.id+'.json'),a.id);m.save(out/(a.id+'.npz'),np.random.default_rng(18000000),dict(stage='parameter-average',sources=a.checkpoints))
print(a.id,flush=True)
