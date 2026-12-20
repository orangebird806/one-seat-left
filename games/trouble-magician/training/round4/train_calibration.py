"""Estimate a bounded log-density correction relative to the online hand posterior.

The first of 16 unordered candidate descriptions is the observed hand. All
other entries are independent draws from the unmodified posterior. Repeated
hands (including repeats of the observation) remain in the classification
loss. The network sees only a participant's view, never the candidate index.
"""
import argparse
import copy
import json
import math
from pathlib import Path
import time

import numpy as np
import torch
from torch import nn
from torch.optim.swa_utils import AveragedModel, get_ema_multi_avg_fn

from net import export, mlp
import replay_rows
from workload import WORKERS

INPUT = 832
EXTRA = 8*128
RECORD = INPUT + 16 * 3


def local_indices(timeline=False):
    """Per-spell evidence plus each opponent's estimated style and our turn context."""
    result = []
    for s in range(8):
        idx = [*range(640+24*s, 664+24*s), *range(48+12*s, 60+12*s),
               *range(144+4*s,148+4*s)]
        for i in range(3):
            at = 320+32*i+4*s
            idx.extend(range(at,at+4))
        idx += [176+8*i+s for i in range(3)]
        idx += [*range(208+14*s,222+14*s), *range(416+8*s,424+8*s),
                *range(608,640), *range(4,10), *range(14,19)]
        assert len(idx) == 120
        if timeline:
            idx += list(range(INPUT+s*128, INPUT+(s+1)*128))
        result.append(idx)
    return result


def encode(rows, shared):
    if shared is None:
        return rows[:, :-48].float() / 255.
    cols, identity = shared
    features = rows.index_select(1, cols).view(len(rows),8,-1)
    features = torch.cat([identity.expand(len(rows), -1, -1), features], 2)
    return features.view(len(rows)*8, -1).float()/255.


def scores(model, rows, bit, shared):
    delta = model(encode(rows,shared))
    if shared is not None:
        delta = delta.reshape(-1, 8, 3).transpose(1,2).reshape(-1,24)
    masks = rows[:, -48:].reshape(-1, 16, 3, 1)
    flags = ((masks >> bit) & 1).flatten(2)
    relative = (delta[:, None, :] * flags).sum(-1).clamp(-2., 2.)
    return relative, delta


def objective(model, rows, bit, shared):
    relative, delta = scores(model, rows, bit, shared)
    return -relative.log_softmax(1)[:, 0].mean() + 0.01 * delta.square().mean()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--train", type=Path, nargs="+", required=True)
    ap.add_argument("--val", type=Path, nargs="+", required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--epochs", type=int, default=18)
    ap.add_argument("--seed", type=int, default=538024)
    ap.add_argument("--batch", type=int, default=4096)
    ap.add_argument("--dropout", type=float, default=0.)
    ap.add_argument("--shared", action="store_true", help="tie the weights across spells")
    ap.add_argument("--timeline", action="store_true", help="include the last eight likelihood changes")
    ap.add_argument("--context", type=float, nargs=4, metavar=("EXPOSURE", "POWER", "NOISE", "FORGET"),
                    help="apply the contextual dragon guard and these inference settings to replays")
    ap.add_argument("--widths", type=int, nargs="+", default=[160, 128, 80])
    ap.add_argument("--device", default="cpu")
    ap.add_argument("--observer", type=Path, default=Path("models/round4/research/reader14.bin"),
                    help="observer for replaying .jsonl inputs")
    ap.add_argument("--workers", type=int, default=WORKERS)
    ap.add_argument("--train-limit", type=int, default=0, help="games per training log, 0 for all")
    ap.add_argument("--val-limit", type=int, default=0, help="games per validation log, 0 for all")
    replay_rows.add_options(ap)
    args = ap.parse_args()
    if (args.batch < 2 or args.epochs < 1 or args.workers < 1 or
            min(args.train_limit, args.val_limit, args.cache_mib) < 0):
        ap.error("invalid batch size, epoch, worker, game or cache count")
    stream = args.val[0].suffix == ".jsonl"
    if any((p.suffix == ".jsonl") != stream for p in args.train+args.val):
        ap.error("use either .jsonl logs or encoded rows for all inputs")
    if not stream and (args.train_limit or args.val_limit or args.context):
        ap.error("game limits and inference settings require .jsonl logs")
    if args.timeline:
        args.shared = True
    args.out.mkdir(parents=True, exist_ok=False)
    device = torch.device(args.device)
    torch.set_num_threads(2)
    torch.manual_seed(args.seed)
    bit = torch.arange(8, device=device, dtype=torch.uint8)
    shared = None
    if args.shared:
        shared = (torch.tensor(local_indices(args.timeline),device=device).flatten(),
                  torch.eye(8,device=device,dtype=torch.uint8)*255)

    columns = RECORD + EXTRA*args.timeline

    def load(path):
        raw = np.memmap(path, mode="c", dtype=np.uint8).reshape(-1, columns)
        return torch.from_numpy(raw).to(device)

    def sources(paths, limit):
        flags = ["--timeline"] if args.timeline else []
        if args.context:
            flags += ["--context", *map(str, args.context)]
        return [[args.exe_dir/"calibration_data", args.observer, "-", str(args.workers),
                 str(limit), *flags, *paths]]

    if stream:
        train, val = replay_rows.datasets(args, sources(args.train, args.train_limit),
                                          sources(args.val, args.val_limit), columns)
    else:
        train = torch.cat([load(path) for path in args.train])
        val = load(args.val[0]) if len(args.val) == 1 else torch.cat([load(p) for p in args.val])
    config = {**vars(args), "replay": stream, "training_rows": len(train), "validation_rows": len(val),
              "torch": torch.__version__, "numpy": np.__version__}
    (args.out / "config.json").write_text(json.dumps(config, default=str, indent=2))
    dims = [128 + 128*args.timeline, *args.widths, 3] if args.shared else [INPUT, *args.widths, 24]
    layers = []
    for layer in mlp(dims, normalize=True):
        layers.append(layer)
        if isinstance(layer, nn.ReLU) and args.dropout:
            layers.append(nn.Dropout(args.dropout))
    model = nn.Sequential(*layers).to(device)
    averaged = AveragedModel(model, multi_avg_fn=get_ema_multi_avg_fn(.95), use_buffers=True)
    optimizer = torch.optim.AdamW(model.parameters(), lr=.003, weight_decay=.015,
                                  fused=(device.type == "cuda"))
    t0 = time.monotonic()
    best = float("inf")

    def batches(epoch):
        blocks = train.tensors(device, args.seed+epoch) if stream else [train]
        for block in blocks:
            for idx in torch.randperm(len(block), device=device).split(args.batch):
                if len(idx) >= min(128, args.batch):
                    yield block.index_select(0, idx)

    for epoch in range(1, args.epochs + 1):
        model.train()
        lr = 0.00008 + 0.003 * (1. + math.cos(math.pi * (epoch-1)/args.epochs)) / 2.
        for step, batch in enumerate(batches(epoch)):
            for g in optimizer.param_groups:
                g["lr"] = lr * (min((step + 1)/64., 1.) if epoch == 1 else 1.)
            loss = objective(model, batch, bit, shared)
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
            if step % 10 == 0:
                averaged.update_parameters(model)
        if not averaged.n_averaged.item():
            raise ValueError("no full training batches, decrease --batch or supply more games")
        evaluation = averaged.module.eval()
        with torch.no_grad():
            batches_val = val.validation(device, args.batch) if stream else val.split(args.batch)
            probe_rows = None
            raw = []
            for batch in batches_val:
                if probe_rows is None:
                    probe_rows = batch[:32].clone()
                raw.append(scores(evaluation, batch, bit, shared)[0].cpu())
            raw = torch.cat(raw)
            scales = [0., .5, .8, 1., 1.2]
            ce = {scale: float(-(raw * scale).log_softmax(1)[:, 0].double().mean()) for scale in scales}
            assert all(np.isfinite(v) for v in ce.values())
            log = dict(epoch=epoch, seconds=round(time.monotonic() - t0, 3),
                       nll_by_scale=ce, mean_nll=ce[1.])
            print(json.dumps(log), flush=True)
            with (args.out / "validation.jsonl").open("a") as f:
                print(json.dumps(log), file=f)
            if ce[1.] < best:
                best = ce[1.]
                selected = epoch
                frozen = copy.deepcopy(evaluation)
    # Save the selected correction once, together with a portable test
    # of the full input-to-24 mapping including tied per-spell weights.
    export(args.out / f"correct-{selected}.bin",
           nn.Sequential(*[m for m in frozen if not isinstance(m, nn.Dropout)]))
    with torch.no_grad():
        probe = encode(probe_rows, None)
        _, logits = scores(frozen, probe_rows, bit, shared)
        (args.out / f"correct-{selected}.probes.json").write_text(json.dumps({
            "x": probe.cpu().tolist(), "y": logits.cpu().tolist()
        }))


if __name__ == "__main__":
    main()
