"""Fit play-style likelihoods from observable casts and stops. Style IDs are offline labels only."""
import argparse
from workload import WORKERS
import copy
import json
import math
from pathlib import Path
import time

import numpy as np
import torch
from torch.nn import functional as F

from net import export, mlp
import replay_rows

INPUT, STYLES, ACTIONS = 208, 5, 9


def pack_rows(rows, device, parts=1):
    """Pack columns containing only 0 and 255, without changing training order."""
    binary = np.ones(rows.shape[1], dtype=bool)
    for part in rows.split(65536):
        a = part.numpy()
        # Arithmetic wraps at 256 for uint8. Of two consecutive integers,
        # one is odd, so 256 divides their product iff the even one is 0 mod 256.
        binary &= ~(a*(a+1)).any(axis=0)
    # Leave fewer than eight spare columns dense.
    ids = np.flatnonzero(binary)
    binary[ids[:len(ids)%8]] = False
    columns = np.r_[np.flatnonzero(~binary), np.flatnonzero(binary)]
    ordering = torch.from_numpy(columns).to(device)
    restore = torch.from_numpy(np.argsort(columns)).to(device)
    dense = int((~binary).sum())
    original = rows.shape[1]
    width = dense + int(binary.sum())//8
    # Interleave the data once at packing time. Parts that do not currently
    # participate in fitting stay on the host, including their permutation.
    storage = device if parts == 1 else "cpu"
    shards = [torch.empty((len(rows[i::parts]), width), dtype=torch.uint8, device=storage)
              for i in range(parts)]
    shift = torch.arange(8, device=device, dtype=torch.uint8)
    chunk = max(1, 32768//parts) * parts
    for start, src in enumerate(rows.split(chunk)):
        # Some drivers register mapped pages for the entire process lifetime.
        # Stage a small private copy instead of pinning a multi-GB input file.
        part = src.clone().to(device).index_select(1, ordering)
        dst = torch.empty((len(src), width), device=device, dtype=torch.uint8)
        dst[:, :dense].copy_(part[:, :dense])
        if dense != original:
            bits = part[:, dense:].reshape(len(src), -1, 8) & 1
            dst[:, dense:].copy_((bits << shift).sum(-1,dtype=torch.uint8))
        offset = start * (chunk//parts)
        for i, shard in enumerate(shards):
            batch = dst[i::parts]
            shard[offset:offset+len(batch)].copy_(batch)

    def unpack(batch):
        if dense == original:
            return batch
        bits = (batch[:, dense:, None] >> shift) & 1
        full = torch.cat([batch[:, :dense], bits.flatten(1)*255], dim=1)
        return full.index_select(1, restore)

    for i, shard in enumerate(shards):
        expected = rows[i::parts][:256].clone().to(device)
        assert torch.equal(unpack(shard[:256].to(device)),expected)
    return shards, unpack


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--normalize", action="store_true")
    ap.add_argument("--four", "--detailed", action="store_true")
    ap.add_argument("--rich", action="store_true")
    ap.add_argument("--sequential", action="store_true",
                    help="include the eight latest opportunities to act")
    ap.add_argument("--hand", type=float, default=0.,
                    help="auxiliary prediction of the acting player's unseen hand")
    ap.add_argument("--families", action="store_true",
                    help="distinguish early and recent turn search from the middle generation")
    ap.add_argument("--pool", type=float, default=0.,
                    help="auxiliary loss on the unsplit turn-search head")
    ap.add_argument("--average", action="store_true",
                    help="smooth weights and running statistics before validation")
    ap.add_argument("--informed", action="store_true", help="condition on the observer's known stones")
    ap.add_argument("--parts", type=int, default=1,
                    help="stream interleaved training shards to limit peak device memory")
    ap.add_argument("--host-val", action="store_true", help="keep validation rows in system memory")
    ap.add_argument("--pack", action="store_true", help="bit pack binary columns on the device")
    ap.add_argument("--extended", action="store_true")
    ap.add_argument("--epochs", type=int, default=18)
    ap.add_argument("--seed", type=int, default=771483)
    ap.add_argument("--batch", type=int, default=8192)
    ap.add_argument("--widths", type=int, nargs="+", default=[128, 96, 64])
    ap.add_argument("--device", default="cpu")
    ap.add_argument("--workers", type=int, default=WORKERS, help="threads for replay encoding")
    replay_rows.add_options(ap)
    args = ap.parse_args()
    global INPUT, STYLES
    if args.parts <= 0 or args.workers <= 0 or args.cache_mib < 0:
        ap.error("invalid part, worker or cache count")
    if args.sequential:
        INPUT, STYLES = 864, 8
    elif args.informed:
        INPUT, STYLES = 736, 8
    elif args.rich:
        INPUT, STYLES = 608, 8
    elif args.four:
        INPUT, STYLES = 480, 8
    elif args.extended:
        INPUT, STYLES = 320, 8
    if args.families:
        if not (args.rich or args.sequential):
            ap.error("--families requires --rich or --sequential")
        STYLES = 10
    if args.pool < 0. or (args.pool and not args.families):
        ap.error("--pool needs --families and a nonnegative coefficient")
    if args.hand < 0. or (args.hand and not args.sequential):
        ap.error("--hand needs --sequential and a nonnegative coefficient")
    outputs = ACTIONS * STYLES
    size_row = 4 + INPUT + 2 * args.sequential
    args.out.mkdir(parents=True, exist_ok=False)
    device = torch.device(args.device)
    torch.set_num_threads(2)
    torch.manual_seed(args.seed)
    stream = not (args.data / "reader_train.bin").exists()
    if device.type == "cuda" and not stream:
        free = torch.cuda.mem_get_info(device)[0]
        hold = 0 if args.host_val else (args.data / "reader_val.bin").stat().st_size
        size = (args.data / "reader_train.bin").stat().st_size
        # Leave headroom for the optimizer, shuffling, and desktop graphics.
        room = max(free - hold - 3 * 1024**3, 1)
        if room < 128 * 1024**2:
            raise RuntimeError("not enough free device memory, try --host-val or --device cpu")
        if not args.pack:
            args.parts = max(args.parts, math.ceil(size/room))
        elif size > room:
            # Most data sets pack to about 60-80% of their original size.
            args.parts = max(args.parts, math.ceil(.85*size/room))

    def load(name):
        data = np.memmap(args.data / f"reader_{name}.bin", mode="c", dtype=np.uint8)
        rows = torch.from_numpy(data.reshape(-1, size_row))
        if (name == "train" and (args.parts > 1 or args.pack)) or (name == "val" and args.host_val):
            return rows
        return rows.to(device)

    if stream:
        mode = {208: "basic", 320: "extended", 480: "detailed", 608: "rich",
                736: "informed", 864: "sequential"}[INPUT]

        def command(name):
            return [[args.exe_dir/"reader_data", args.data/f"{name}.jsonl", "-",
                     str(args.workers), mode]]

        train, val = replay_rows.datasets(args, command("train"), command("val"), size_row)
        total = len(train)
    else:
        train, val = load("train"), load("val")
        total = len(train)
        if args.pack:
            blocks, unpack = pack_rows(train, device, args.parts)
            del train
        else:
            blocks = [train[i::args.parts] for i in range(args.parts)]

    def training_blocks(epoch):
        if stream:
            yield from train.tensors(device, args.seed+epoch)
        else:
            for part in range(args.parts):
                yield blocks[(part+epoch)%args.parts].contiguous().to(device)

    config = {**vars(args), "replay": stream, "training_rows": total, "validation_rows": len(val),
              "torch": torch.__version__, "numpy": np.__version__}
    (args.out / "config.json").write_text(json.dumps(config,default=str,indent=2))
    model = mlp([INPUT, *args.widths, outputs + (16 if args.hand else 0)],
                normalize=args.normalize).to(device)
    averaged = None
    if args.average:
        from torch.optim.swa_utils import AveragedModel, get_ema_multi_avg_fn
        averaged = AveragedModel(model, multi_avg_fn=get_ema_multi_avg_fn(.95), use_buffers=True)
    evaluation = model if averaged is None else averaged.module
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.003, weight_decay=0.003,
                                  fused=(device.type == "cuda"))
    ids = torch.arange(ACTIONS, device=device)[None]
    powers = torch.arange(8, device=device, dtype=torch.uint8)

    def actor():
        if not args.hand:
            return evaluation
        net = copy.deepcopy(evaluation)
        head = net[-1]
        head.weight = torch.nn.Parameter(head.weight[:outputs])
        head.bias = torch.nn.Parameter(head.bias[:outputs])
        head.out_features = outputs
        return net

    def run(rows, network):
        style, action, minimum, stop = rows[:, :4].long().unbind(1)
        legal = (ids >= minimum[:, None]) | ((ids == 0) & (stop[:, None] == 1))
        # Auxiliary labels, if present, are not part of x.
        x = rows[:, 4:4+INPUT].float() / 255.
        raw = network(x)
        y = raw[:, :outputs].view(-1, STYLES, ACTIONS)
        logits = y.gather(1, style[:,None,None].expand(-1, 1, ACTIONS)).squeeze(1)
        pooled = y[:, 6].masked_fill(~legal, -1.e8) if args.pool else None
        return logits.masked_fill(~legal, -1.e8), action, style, pooled, raw[:, outputs:]

    t0 = time.monotonic()
    for epoch in range(1,args.epochs+1):
        model.train()
        lr = 0.00009 + 0.003 * (1. + math.cos(math.pi * (epoch-1)/args.epochs)) / 2.
        for g in optimizer.param_groups:
            g["lr"] = lr
        for block in training_blocks(epoch):
            for i, index in enumerate(torch.randperm(len(block),device=device).split(args.batch)):
                if len(index) < (2 if stream else 256):
                    continue
                batch = block.index_select(0, index)
                rows = unpack(batch) if args.pack and not stream else batch
                logits, action, style, broad, auxiliary = run(rows, model)
                loss = F.cross_entropy(logits, action)
                if args.hand:
                    targets = ((rows[:, -2:, None] >> powers) & 1).flatten(1).float()
                    loss = loss + args.hand * F.binary_cross_entropy_with_logits(auxiliary, targets)
                if args.pool:
                    extra = F.cross_entropy(broad,action,reduction="none")
                    loss = loss + args.pool * ((style>=8) * extra).mean()
                optimizer.zero_grad(set_to_none=True)
                loss.backward()
                optimizer.step()
                if averaged is not None and i%10 == 0:
                    averaged.update_parameters(model)
            del block
        evaluation.eval()
        with torch.no_grad():
            summary = []
            for rows in (val.validation(device,args.batch) if stream else val.split(args.batch)):
                if not summary:
                    probe = rows[:32,4:4+INPUT].to(device).float()/255.
                staged = rows.clone() if args.host_val and not stream else rows
                logits, action, style, _, _ = run(staged.to(device), evaluation)
                correct = (logits.argmax(1) == action).float()
                nll = F.cross_entropy(logits, action, reduction="none")
                summary.append(torch.stack([style, correct, nll],1))
            rows = torch.cat(summary).cpu().numpy()
            assert np.isfinite(rows).all()
            metrics = {str(i):dict(zip(["accuracy","nll"], map(float,rows[rows[:,0]==i,1:].mean(0,dtype=np.float64))))
                       for i in range(STYLES) if np.any(rows[:,0]==i)}
            report = dict(epoch=epoch, seconds=round(time.monotonic()-t0,3), lr=lr, metrics=metrics)
            print(json.dumps(report),flush=True)
            with (args.out / "validation.jsonl").open("a") as f:
                print(json.dumps(report),file=f)
            if epoch in (1,4,8,12,args.epochs):
                export(args.out/f"reader-{epoch}.bin",actor())
    with torch.no_grad():
        (args.out/"probes.json").write_text(json.dumps({
            "x":probe.cpu().tolist(), "y":actor()(probe).cpu().tolist()
        }))


if __name__ == "__main__":
    main()
