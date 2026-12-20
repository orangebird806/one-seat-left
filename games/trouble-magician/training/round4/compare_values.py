"""Compare portable evaluators on exactly the same held-out handoffs."""
import argparse
import json
from pathlib import Path
import struct

import numpy as np
import torch
from torch.nn import functional as F


def decode(path, device):
    with path.open('rb') as f:
        assert f.read(8) == b"TMN1\4\0\0\0"
        layers = []
        for _ in range(4):
            a, b = struct.unpack("<II", f.read(8))
            w = np.frombuffer(f.read(4*(a+1)*b), "<f4").copy().reshape(a+1, b)
            layers.append(torch.from_numpy(w).to(device))
        assert not f.read(1)
        return layers


def evaluate(weights, data, outcomes=None):
    n = weights[0].shape[0]-1
    x = data[:, :n].float()/255.
    layer = x
    for i, w in enumerate(weights):
        layer = torch.addmm(w[0], layer if i == 0 else layer.relu(), w[1:])
    logits = layer[:, :5]+x[:, 21:221:40].clamp_min(.001).log()
    logp = F.log_softmax(logits.masked_fill(~x[:, 16:216:40].bool(), -1.e8), dim=1)
    own = logp[:, 0].exp()
    if layer.shape[1] == 5:
        return own
    if layer.shape[1] == 13:
        if outcomes is None:
            raise ValueError("need the .outcomes file emitted by aware_data --response-val")
        end, gain = outcomes.unbind(1)
        return ((gain + (1.-end)*own[:, None]) * layer[:, 5:13].softmax(1)).sum(1)
    if layer.shape[1] == 24:
        logits = layer[:, 5:15].masked_fill(~x[:,672:682].bool(), -1.e8)
        lo, hi = x[:,683:692], x[:,693:702]
        gains = lo + (hi-lo)*layer[:,15:24].sigmoid()
        return (logits.softmax(1) * torch.cat([own[:,None], gains],1)).sum(1)
    raise ValueError("unknown value head")


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--data", type=Path, nargs='+', required=True, help="files with the same labels")
    p.add_argument("--inputs", type=int, nargs='+', required=True)
    p.add_argument("--device", default="cpu")
    p.add_argument("models", type=Path, nargs='+')
    args = p.parse_args()
    torch.set_num_threads(2)
    d = torch.device(args.device)
    sets = {}
    labels = None
    outcomes = None
    events = None
    for width, path in zip(args.inputs, args.data, strict=True):
        data = np.memmap(path, mode='c', dtype='u1').reshape(-1, width+32)
        sets[width] = torch.from_numpy(data).to(d)
        if labels is not None:
            assert np.array_equal(labels, data[:, width:width+30])
        labels = data[:, width:width+30]
        if Path(str(path)+".outcomes").exists():
            branch = np.fromfile(str(path)+".outcomes","<f4").reshape(len(data),2,8)
            outcomes = torch.from_numpy(branch).to(d)
        if width == 704 and np.any(data[:,width+30] > 0):
            events = torch.from_numpy(data[:,width+30].astype(int)).to(d)
    target = torch.from_numpy(labels[:,0].astype('f')+256*labels[:,1].astype('f')).to(d)/65535.
    ambiguous = torch.from_numpy(labels[:,20:25].max(1)>=5).to(d)
    for model in args.models:
        w = decode(model, d)
        data = sets[w[0].shape[0]-1]
        prediction = torch.cat([evaluate(w, data[i:i+8192],
                                         None if outcomes is None else outcomes[i:i+8192])
                                for i in range(0, len(data), 8192)])
        gaps = (prediction-target)**2
        nll = F.binary_cross_entropy(prediction.clamp(1e-7, 1.-1e-7),target,reduction="none")
        result = dict(model=str(model), rows=len(labels), nll=float(nll.mean()), mse=float(gaps.mean()),
                      late_nll=float(nll[ambiguous].mean()), late_mse=float(gaps[ambiguous].mean()))
        if events is not None:
            result.update(ends_in_next_turn=int((events>0).sum()),
                          ends_nll=float(nll[events>0].mean()), continues_nll=float(nll[events==0].mean()))
        print(json.dumps(result))


if __name__ == "__main__":
    main()
