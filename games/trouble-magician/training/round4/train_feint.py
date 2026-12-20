"""Predict paired treatment outcomes for a known, non-lethal dragon miscast.

A training row contains one participant feature vector and five different
outcomes after the same public history. Seventeen of the 25 auxiliary and
primary predictions are discarded at export. The index of a player's policy
is used by the simulator only, never as an input to this model.
"""
import argparse
import copy
import json
import math
from pathlib import Path

import numpy as np
import torch
from torch import nn
from torch.nn import functional as F

from net import mlp, export

INPUT = 832
KEEP = [0, 5, 10, 15, 20, 12, 17, 22]
WEIGHTS = [3., .8, .75, .6, .4]


def unpack(files, device):
    rows = np.concatenate([np.fromfile(path, "u1").reshape(-1, INPUT+32) for path in files])
    columns = rows[:, INPUT:INPUT+30].reshape(-1, 5, 6)
    labels = columns[:, :, :5] / np.array([255., 255., 1., 255., 1.])
    # In stratified records the call and match-end labels count how many
    # of the three continuations led to that outcome.
    draws = np.where(rows[:, -1] & 128, 3., 1.)
    labels[:, :, 2] /= draws[:, None]
    labels[:, :, 4] /= draws[:, None]
    assert np.all((0. <= labels) & (labels <= 1.)) and np.all(columns[:, 2:, 5] > 0)
    return (torch.tensor(rows[:, :INPUT], device=device, dtype=torch.float32) / 255.,
            torch.tensor(labels, device=device, dtype=torch.float32))


def decode(x, z):
    # Estimate changes relative to the normal continuation, especially
    # important near zero. The ordinary estimate is a decision-time input.
    logodds = torch.logit(x[:, 736], eps=.01)
    return z.reshape(-1, 5, 5) + F.pad(logodds[:, None, None], (0, 4))


def diagnostics(ensemble, x, target):
    """Compare models on the first eligible signal, before any listener history."""
    probs = ensemble.mean(0)
    caller = probs[:, :, 0]
    reply = probs[:, 2:, 2]
    ignore = x[:, 743]
    guard = (1.-ignore)*.35
    arms = ensemble[:, :, :, 0]
    delta = ((1. - guard - ignore)*(arms[:, :, 2] - arms[:, :, 0])
             + guard*(arms[:, :, 3] - arms[:, :, 1])
             + ignore*(arms[:, :, 4] - arms[:, :, 0]))
    margin = .003 + .15*delta.std(0, correction=int(len(arms)>1))
    ok = ((delta.mean(0) > margin) & (caller[:, 2] - caller[:, 0] > .02)
          & (caller[:, 3] - caller[:, 1] >= -.10)
          & (ignore <= .8) & (x[:, 736] < .92)
          & (caller[:, 2] - caller[:, 4] > .02)
          & (reply[:, 2] - reply[:, 0] > .10))
    chosen = target[ok]
    shares = chosen[:, :, 0].sum(0)
    calls = chosen[:, :, 2].sum(0)
    return dict(n=len(chosen), shares=shares.tolist(), replies=calls.tolist())


def fit(args, seed, train, val):
    torch.manual_seed(seed)
    weights = torch.tensor(WEIGHTS, device=args.device)
    net = mlp([INPUT, 160, 128, 80, 25], normalize=True)
    layers = []
    for layer in net:
        layers.append(layer)
        if isinstance(layer, nn.ReLU):
            layers.append(nn.Dropout(args.dropout))
    model = nn.Sequential(*layers).to(args.device)
    opt = torch.optim.AdamW(model.parameters(), lr=.002, weight_decay=.04)
    tx, ty = train
    vx, vy = val
    best, selected, predictions = math.inf, None, None
    for epoch in range(1, args.epochs+1):
        model.train()
        for group in opt.param_groups:
            group["lr"] = .00008 + .00125 * (1. + math.cos(math.pi * (epoch-1)/args.epochs))
        for idx in torch.randperm(len(tx), device=args.device).split(args.batch):
            if len(idx) < 16:
                continue
            x, y = tx.index_select(0, idx), ty.index_select(0, idx)
            logits = decode(x, model(x))
            ce = F.binary_cross_entropy_with_logits(logits, y, reduction="none")
            loss = (ce * weights).mean()
            # Couple arms of the same case, whose outcomes are correlated.
            error = logits[:, :, 0].sigmoid() - y[:, :, 0]
            diff = error[:, [2, 3, 2]] - error[:, [0, 1, 4]]
            loss = loss + args.contrast * diff.square().mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
        with torch.no_grad():
            model.eval()
            z = decode(vx, model(vx))
            ce = F.binary_cross_entropy_with_logits(z, vy, reduction="none")
            criterion = float((ce * weights).mean())
            assert math.isfinite(criterion)
            probs = z.sigmoid()
            effect_error = probs[:, :, 0] - vy[:, :, 0]
            diff = effect_error[:, [2, 3, 2]] - effect_error[:, [0, 1, 4]]
            row = dict(epoch=epoch, seed=seed, nll=criterion,
                       caller_nll=float(ce[:, :, 0].mean()),
                       contrast_rmse=float(diff.square().mean().sqrt()))
            with (args.out / "validation.jsonl").open("a") as fp:
                print(json.dumps(row), file=fp)
            if criterion < best:
                best, selected, predictions = criterion, row, probs
                actor = nn.Linear(80, len(KEEP), device=args.device)
                actor.weight.copy_(model[-1].weight[KEEP])
                actor.bias.copy_(model[-1].bias[KEEP])
                frozen = nn.Sequential(*[copy.deepcopy(layer) for layer in model[:-1]
                                         if not isinstance(layer, nn.Dropout)], actor).eval()
    name = f"feint-{seed}"
    export(args.out / (name+".bin"), frozen)
    with torch.no_grad():
        probe = vx[:32]
        (args.out / (name+".probes.json")).write_text(json.dumps({
            "x": probe.cpu().tolist(), "y": frozen(probe).cpu().tolist()}))
    print(json.dumps(selected), flush=True)
    return predictions


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument("--train", type=Path, nargs="+", required=True)
    cli.add_argument("--val", type=Path, nargs="+", required=True)
    cli.add_argument("--out", type=Path, required=True)
    cli.add_argument("--seeds", type=int, nargs="+", default=[208421, 249504, 458099, 673158])
    cli.add_argument("--device", default="cpu")
    cli.add_argument("--batch", type=int, default=512)
    cli.add_argument("--dropout", type=float, default=.3)
    cli.add_argument("--contrast", type=float, default=.5)
    cli.add_argument("--epochs", type=int, default=28)
    args = cli.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    torch.set_num_threads(2)
    train = unpack(args.train, args.device)
    val = unpack(args.val, args.device)
    config = {**vars(args), "training_rows": len(train[0]), "validation_rows": len(val[0]),
              "torch": torch.__version__, "numpy": np.__version__}
    (args.out / "config.json").write_text(json.dumps(config, indent=2, default=str))
    ensemble = torch.stack([fit(args, seed, train, val) for seed in args.seeds])
    print(json.dumps(diagnostics(ensemble, *val)))
    np.save(args.out / "predictions.npy", ensemble.mean(0).cpu().numpy())
    np.save(args.out / "ensemble.npy", ensemble.cpu().numpy())


if __name__ == "__main__":
    main()
