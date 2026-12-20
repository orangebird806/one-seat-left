"""Seat-rotated round value calibration, trained entirely on recorded matches.

Use the dynamic program over empirical round outcomes as a prior. Players may
change strategy at match point. Start with the current table, bootstrap the
observed transition into the next round, and regularize a score-dependent
correction toward zero. Exports contain only probability tables.
"""
import argparse
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F


def tables(path, field):
    raw = np.fromfile(path, "<f4")
    if field:
        assert len(raw) == 15*4096*4
        return {4: raw.reshape(-1, 4)}
    data, at = {}, 0
    for n in range(2, 6):
        count = n * 8**n
        data[n] = raw[at:at+count].reshape(-1, n)
        at += count
    assert len(raw) == at
    return data


def transitions(raw, n, field):
    mask = (raw[:, 0] == n)
    if not field:
        mask &= raw[:, 6] == (1 << n) - 1
    rows = raw[mask]
    players = np.arange(n)
    layout = rows[:, 5].astype(np.int64)
    winners = (rows[:, 7, None] >> players) & 1
    terminal = rows[:, 4].astype(bool)
    score = rows[:, 8:8+n]
    after = rows[:, 13:13+n]
    assert np.array_equal(terminal, (after.max(1) >= 8))
    assert np.all(layout > 0) and np.all(after >= score)
    assert np.all(winners.sum(1) > 0)
    gain = after - score
    # Validate the actual winner on every terminal transition, including ties.
    ranks = (gain*8 + rows[:, 18:18+n]) * (after >= 8)
    assert np.array_equal(winners[terminal], (ranks == ranks.max(1,keepdims=True))[terminal])
    delta = rows[:, 3].astype(np.int64)
    order = (players - delta[:, None]) % n
    idx = score @ (8**players)
    post = ((after.clip(max=7) << (3*order))).sum(1)
    if field:
        following = ((layout >> delta) | (layout << (n-delta))) & ((1 << n)-1)
        post += 4096 * (following-1)
        idx += 4096 * (layout-1)
    post[terminal] = 0
    # Next-round lookup is in the new starter's coordinates.
    mid = np.flatnonzero(~terminal)
    assert np.array_equal(post[mid], idx[mid+1])
    assert np.array_equal(rows[mid, 28:], rows[mid+1, 28:])
    assert np.array_equal(np.take_along_axis(winners[mid+1], order[mid], 1), winners[mid])
    label = winners / winners.sum(1, keepdims=True)
    return idx, post, order, terminal, label.astype(np.float32), rows[:, 1]


def design(n, base, field):
    i = np.arange(len(base))[:, None]
    scores = (i >> (3*np.arange(n))) & 7
    classes = (((i//4096 + 1) >> np.arange(n)) & 1 if field else np.ones_like(scores))
    highest = scores.max(1, keepdims=True)
    margin = scores - highest
    arrays = [base, base**.5, scores/7., scores>=4, scores>=5, scores>=6, scores>=7,
              scores==0, scores<=1, margin/7., margin==0, classes, classes*scores/7.,
              (scores>=5)*classes]
    return np.concatenate(arrays,axis=1).astype(np.float32)


def log_loss(model, val):
    idx, _, _, _, y, rounds = val
    losses = -(y*np.log(model[idx].clip(min=1e-8))).sum(1)
    return losses, float(losses[rounds>1].mean(dtype=np.float64))


def uncertainty(a,b, val):
    # Group all noninitial predictions on the same deal.
    delta = a-b
    rounds = val[-1]
    use = rounds>1
    error = (delta - delta[use].mean()) * use
    clustered = np.add.reduceat(error, np.flatnonzero(rounds==1))
    return float(np.linalg.norm(clustered) / use.sum())


def fit(base, train, val, args, device):
    n = base.shape[1]
    features = torch.from_numpy(design(n, base, args.field)).to(device)
    offset = torch.from_numpy(np.log(base.clip(min=1.e-6))).to(device)
    prior = torch.tensor(base, device=device)
    model = nn.Sequential(nn.Linear(features.shape[1], 64),nn.SiLU(),nn.Linear(64, 32),
                          nn.SiLU(), nn.Linear(32,n)).to(device)
    nn.init.zeros_(model[-1].weight)
    nn.init.zeros_(model[-1].bias)
    opt = torch.optim.AdamW(model.parameters(),lr=.004, weight_decay=.02,
                            fused=(device.type=="cuda"))
    idx, after, rotate, terminal, final, _ = [torch.from_numpy(v).to(device) for v in train]
    def predict(states):
        z = model(features.index_select(0, states))
        return F.log_softmax(offset.index_select(0,states)+z.clamp(-1.75,1.75),1)
    all_states = torch.arange(len(base), device=device)
    current = prior
    best = base
    original = log_loss(base,val)
    low = original[1]
    pick = 0
    for epoch in range(1,args.epochs+1):
        with torch.no_grad():
            future = torch.gather(current.index_select(0,after),1,rotate)
            boot = torch.where(terminal[:,None],final,.85*future+.15*final)
            target = torch.lerp(boot,prior.index_select(0,idx),.06)
        for group in opt.param_groups:
            group["lr"] = .0002+.0038*(1.-(epoch-1)/args.epochs)
        for sample in torch.randperm(len(idx), device=device).split(args.batch):
            truth = target.index_select(0,sample)
            pred = predict(idx.index_select(0,sample))
            loss = -(truth * pred).sum(1).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
        with torch.no_grad():
            fresh = predict(all_states).exp()
            current = fresh if epoch==1 else .55 * current + .45 * fresh
            table = current.cpu().numpy()
            _, score = log_loss(table, val)
        if score < low:
            low, pick, best = score, epoch, table
    mse = float(np.mean((best-base)**2)**.5)
    return best, dict(epoch=pick, nll=low, gain=original[1]-low, rms_delta=mse,
                      se=uncertainty(original[0],log_loss(best,val)[0],val))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base",type=Path,required=True)
    ap.add_argument("--compare",type=Path,nargs="*",default=[])
    ap.add_argument("--train",type=Path)
    ap.add_argument("--val",type=Path,required=True)
    ap.add_argument("--out",type=Path)
    ap.add_argument("--field",action="store_true")
    ap.add_argument("--seed",type=int,default=291155)
    ap.add_argument("--epochs",type=int,default=20)
    ap.add_argument("--batch",type=int,default=4096)
    ap.add_argument("--device",default="cpu")
    args=ap.parse_args()
    assert bool(args.out)==bool(args.train)
    torch.set_num_threads(2)
    torch.manual_seed(args.seed)
    base = tables(args.base,args.field)
    alternative = [tables(path,args.field) for path in args.compare]
    train = None if args.train is None else np.fromfile(args.train,"u1").reshape(-1,32)
    val = np.fromfile(args.val,"u1").reshape(-1,32)
    result=[]
    for n, prior in base.items():
        validation = transitions(val, n, args.field)
        losses,score=log_loss(prior,validation)
        row=dict(players=n, rows=len(validation[0]), nll=score)
        for path, table in zip(args.compare,alternative,strict=True):
            compare,nll=log_loss(table[n], validation)
            row[str(path)]=dict(nll=nll, gain=score-nll, se=uncertainty(losses,compare,validation))
        if train is not None:
            table,row["fit"]=fit(prior, transitions(train,n,args.field), validation,args,
                                 torch.device(args.device))
            result.append(table)
        print(json.dumps(row),flush=True)
    if train is not None:
        with args.out.open("xb") as fp:
            for y in result:
                assert np.all(y>=0) and np.allclose(y.sum(1),1.)
                y.astype("<f4").tofile(fp)


if __name__=="__main__":
    main()
