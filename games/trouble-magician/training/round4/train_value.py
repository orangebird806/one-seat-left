"""Supervised after-turn estimates, with auxiliary predictions of round outcomes."""
import argparse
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

INPUT = 224


def decode(records):
    x = records[:, :INPUT].float() / 255.
    label = records[:, INPUT:]
    raw = label[:, :10].reshape(-1, 5, 2).float()
    share = (raw[:, :, 0] + 256. * raw[:, :, 1]) / 65535.
    gain = label[:, 10:15].float()
    alive = (label[:, 15:20] > 0).float()
    winner = label[:, 26].long()
    clear = label[:, 27].float()
    active = x[:, 16:216:40].bool()
    base = x[:, 21:221:40].clamp_min(0.001)
    return x, share, gain, alive, winner, clear, active, base


def losses(model, records, response=0., outcomes=None, reach=0., split=0.):
    x, target, gain, alive, winner, clear, active, base = decode(records)
    raw = model(x)
    logits = (raw[:, :5] + base.log()).masked_fill(~active, -1.e8)
    logp = F.log_softmax(logits, dim=-1)
    terms = -(target * logp).sum(1)
    self_logit = logits[:, 0] - torch.logsumexp(logits[:, 1:], dim=1)
    own = F.binary_cross_entropy_with_logits(self_logit, target[:, 0], reduction="none")
    primary = terms + own
    predicted = logp[:, 0].exp()
    other = raw[:, 5:]
    if response:
        action = records[:, INPUT+30].long()
        continues = 1. - records[:, INPUT+31].float()
        reply, other = other[:, :8], other[:, 8:]
        primary = primary * continues + response * F.cross_entropy(reply, action, reduction="none")
        if outcomes is not None:
            ends, gains = outcomes.unbind(1)
            predicted = ((gains + (1.-ends) * predicted[:, None]) * reply.softmax(dim=-1)).sum(1)
            own = F.binary_cross_entropy(predicted.clamp(1e-7, 1.-1e-7), target[:, 0], reduction="none")
    if split:
        # First declaration, subsequent result given the opener and survival,
        # interpolation within the legal payoff bounds for that result.
        first = other[:, :8]
        available = x[:, -80:].reshape(-1, 8, 10).bool()
        events = other[:, 8:88].reshape(-1, 8, 10).masked_fill(~available, -1.e8)
        fractions = other[:, 88:97].sigmoid()
        other = other[:, 97:]
        bounds = records[:, INPUT+32:].float().reshape(-1, 8, 2, 9) / 255.
        low, high = bounds.unbind(2)
        gains = low + (high-low)*fractions[:, None, :]
        values = torch.cat((predicted[:, None, None].expand(-1, 8, 1), gains), 2)
        continuation = (values * events.softmax(2)).sum(2)
        ends, immediate = x[:, -96:-88], x[:, -88:-80]
        conditional = immediate + (1.-ends) * continuation
        predicted = (conditional * first.softmax(1)).sum(1)
        # The high bit marks a terminal first cast. It includes a final owl
        # whose mandatory secret choice has not yet been made.
        opening = records[:, INPUT+31].long()
        event = records[:, INPUT+30].long()
        index = opening & 7
        survived = opening < 8
        actual = index[:, None, None].expand(-1, 1, 10)
        event_logits = events.gather(1, actual).squeeze(1)
        chosen = values.gather(1, actual).squeeze(1).gather(1, event[:, None]).squeeze(1)
        def entropy(p):
            return F.binary_cross_entropy_with_logits(
                torch.logit(p, eps=1e-7), target[:, 0], reduction="none")
        own = entropy(predicted)
        primary = (primary * (event == 0) + split * F.cross_entropy(first, index, reduction="none")
                   + reach * survived * F.cross_entropy(event_logits, event, reduction="none")
                   + entropy(chosen) * (survived & (event != 0)) + .7 * own)
    elif reach:
        # The opening spell and observed event are labels only. The legal
        # event mask and bounds came from enumerating the visible hand.
        event = records[:, INPUT+30].long()
        possible = x[:, 672:682].bool()
        low, high = x[:, 683:692], x[:, 693:702]
        logits = other[:, :10].masked_fill(~possible, -1.e8)
        gains = low + (high-low) * other[:, 10:19].sigmoid()
        values = torch.cat([predicted[:, None], gains], 1)
        observed = values.gather(1, event[:, None]).squeeze(1)
        predicted = (values * logits.softmax(1)).sum(1)
        def entropy(p):
            return F.binary_cross_entropy_with_logits(
                torch.logit(p, eps=1e-7), target[:, 0], reduction="none")
        own = entropy(predicted)
        primary = (primary * (event == 0) + reach * F.cross_entropy(logits, event, reduction="none")
                   + entropy(observed) * (event != 0) + .5 * own)
        other = other[:, 19:]
    aux = F.cross_entropy(other[:, :6], winner, reduction="none")
    health = F.binary_cross_entropy_with_logits(other[:, 6:11], alive, reduction="none")
    points = (other[:, 11:16] - gain).square()
    empty = F.binary_cross_entropy_with_logits(other[:, 16], clear, reduction="none")
    total = primary + 0.16 * aux + 0.12 * empty + (
        active * (0.14 * health + 0.035 * points)).sum(1)
    return total.mean(), own, (predicted - target[:, 0]).square()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--train", type=Path, nargs="+", required=True)
    ap.add_argument("--val", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--epochs", type=int, default=32)
    ap.add_argument("--seed", type=int, default=282712)
    ap.add_argument("--batch", type=int, default=4096)
    ap.add_argument("--parts", type=int, default=1,
                    help="interleave training blocks and transfer one block to the device at a time")
    ap.add_argument("--widths", type=int, nargs="+", default=[128, 96, 64])
    ap.add_argument("--device", default="cpu")
    ap.add_argument("--profiles", type=Path, default=Path("models/round4/research/fprofiles1.bin"),
                    help="continuation table for --population replay histories")
    ap.add_argument("--tracked", type=Path, nargs="+", default=[],
                    help="histories with per-seat readings for --reach without --population")
    replay_rows.add_options(ap)
    ap.add_argument("--four", action="store_true", help="train the 416-feature dedicated four-seat evaluator")
    ap.add_argument("--population", action="store_true", help="use a 704-feature adaptive four-seat model")
    ap.add_argument("--aware", action="store_true", help="include observations and secret asymmetry, optionally with --all")
    ap.add_argument("--response", type=float, default=0.,
                    help="conditional evaluator, weight of the next player's opening spell loss")
    ap.add_argument("--reach", type=float, default=0.,
                    help="weight of the masked next-turn outcome loss")
    ap.add_argument("--split", type=float, default=0.,
                    help="also condition the reachable outcomes on the opening spell")
    ap.add_argument("--all", action="store_true", help="use the 512-feature endgame evaluator for all seats")
    ap.add_argument("--normalize", action="store_true", help="fold learned batch norms into exported weights")
    ap.add_argument("--average", action="store_true",
                    help="evaluate an exponential average of network parameters and normalization statistics")
    args = ap.parse_args()
    if args.parts < 1:
        ap.error("--parts must be positive")
    if args.response:
        if args.response < 0. or args.population or args.all or args.four:
            ap.error("--response needs a positive loss weight and the four-seat aware model")
        args.aware = True
    if args.reach:
        if args.reach < 0. or args.all or args.four or args.response:
            ap.error("--reach needs a positive loss weight and the four-seat aware model")
        args.aware = True
    if args.split and (args.split < 0. or not args.reach):
        ap.error("--split requires a positive weight and --reach")
    global INPUT
    if args.population or args.reach:
        INPUT = 736 if args.population and args.reach else 704
        if args.split:
            INPUT += 96
        args.widths = [160, 128, 80]
    elif args.four or args.all or args.aware:
        INPUT = {(True,True):832, (True,False):672, (False,True):512, (False,False):416}[args.aware,args.all]
        args.widths = [160, 128, 80]
    args.out.mkdir(parents=True, exist_ok=False)
    device = torch.device(args.device)
    torch.set_num_threads(2)
    torch.manual_seed(args.seed)

    columns = INPUT + 32 + (144 if args.split else 0)

    def load(path):
        data = np.memmap(path, mode="c", dtype=np.uint8)
        return torch.from_numpy(data.reshape(-1, columns)).to(device)

    stream = args.val.suffix == ".jsonl"
    if any((p.suffix == ".jsonl") != stream for p in args.train):
        ap.error("train and validation need the same input format")
    if stream:
        if args.response or args.four or not (args.aware or args.population) or args.cache_mib < 0:
            ap.error("replay histories need --aware, --reach, or --population and a nonnegative cache")
        if args.tracked and (args.population or not args.reach):
            ap.error("--tracked names the tracked subset in a static --reach fit")
        if not set(args.tracked) <= set([args.val, *args.train]):
            ap.error("--tracked contains an unused replay")

        def command(path):
            prefix = path.with_suffix("")
            if not path.with_suffix(".bin").is_file():
                ap.error(f"missing {prefix}.bin, record the source with --handoffs first")
            if args.population or path in args.tracked:
                flags = (["--reach"] if args.population else ["--static"]) if args.reach else []
                if args.split:
                    flags.append("--split")
                table = args.profiles if args.population else "neutral"
                return [args.exe_dir/"population_data", table, prefix, "-", *flags]
            flags = (["--all"] if args.all else ["--split"] if args.split else
                     ["--reach"] if args.reach else [])
            return [args.exe_dir/"aware_data", *flags, "-", prefix]

        dataset, val = replay_rows.datasets(args, map(command, args.train), [command(args.val)], columns)
        count = len(dataset)
    else:
        size = sum(path.stat().st_size for path in args.train)
        if device.type == "cuda":
            # Keep space for the optimizer, validation and the desktop.
            free = torch.cuda.mem_get_info(device)[0] - args.val.stat().st_size
            room = min(8*1024**3, free - 3*1024**3)
            if room < 128*1024**2:
                raise RuntimeError("not enough free device memory")
            args.parts = max(args.parts, math.ceil(size/room))
        count = size//columns
        if count < args.parts:
            ap.error("fewer examples than requested parts")
        storage = device if args.parts == 1 else "cpu"
        blocks = [torch.empty((len(range(i, count, args.parts)), columns), dtype=torch.uint8,
                              device=storage) for i in range(args.parts)]
        offset = 0
        for path in args.train:
            data = np.memmap(path, mode="c", dtype=np.uint8).reshape(-1, columns)
            for i, block in enumerate(blocks):
                first = (i-offset)%args.parts
                part = data[first::args.parts]
                pos = (offset+first)//args.parts
                for j in range(0,len(part),32768):
                    raw = torch.from_numpy(part[j:j+32768].copy())
                    block[pos+j:pos+j+len(raw)].copy_(raw)
            offset += len(data)
        assert offset == count
        val = load(args.val)
    outcomes = None
    if args.response:
        data = np.fromfile(str(args.val)+".outcomes", dtype="<f4").reshape(len(val), 2, 8)
        outcomes = torch.from_numpy(data).to(device)
    config = {**vars(args), "replay": stream, "training_rows": count, "validation_rows": len(val),
              "torch": torch.__version__, "numpy": np.__version__}
    (args.out / "config.json").write_text(json.dumps(config,default=str,indent=2))
    outputs = 102 if args.split else 24 if args.reach else 13 if args.response else 5
    model = mlp([INPUT, *args.widths, outputs+17], normalize=args.normalize).to(device)
    averaged = None
    if args.average:
        from torch.optim.swa_utils import AveragedModel, get_ema_multi_avg_fn
        averaged = AveragedModel(model, multi_avg_fn=get_ema_multi_avg_fn(.95), use_buffers=True)
    evaluation = model if averaged is None else averaged.module
    optimizer = torch.optim.AdamW(model.parameters(), lr=0.003, weight_decay=0.012,
                                  fused=(device.type == "cuda"))

    def save(name):
        # Drop the auxiliary heads at export.
        actor = copy.deepcopy(evaluation)
        actor[-1] = torch.nn.Linear(args.widths[-1],outputs,device=device)
        actor[-1].weight.copy_(evaluation[-1].weight[:outputs])
        actor[-1].bias.copy_(evaluation[-1].bias[:outputs])
        export(args.out / f"{name}.bin", actor)
        (args.out/f"{name}.probes.json").write_text(json.dumps({
            "x":probe.cpu().tolist(), "y":evaluation(probe)[:,:outputs].cpu().tolist()
        }))

    t0 = time.monotonic()
    best = float("inf")

    def batches(epoch):
        chunks = (dataset.tensors(device, args.seed+epoch) if stream else
                  (blocks[(i+epoch)%args.parts].to(device) for i in range(args.parts)))
        for train in chunks:
            for index in torch.randperm(len(train),device=device).split(args.batch):
                if len(index) >= (2 if stream else 256):
                    yield train.index_select(0, index)
            del train

    for epoch in range(1,args.epochs+1):
        model.train()
        lr = 0.00008 + 0.003 * (1. + math.cos(math.pi * (epoch-1)/args.epochs)) / 2.
        for g in optimizer.param_groups:
            g["lr"] = lr
        for step, batch in enumerate(batches(epoch)):
            loss, _, _ = losses(model, batch, args.response,
                                reach=args.reach, split=args.split)
            optimizer.zero_grad(set_to_none=True)
            loss.backward()
            optimizer.step()
            if averaged is not None and step % 10 == 0:
                averaged.update_parameters(model)
        evaluation.eval()
        with torch.no_grad():
            summary = []
            batches_val = val.validation(device, args.batch) if stream else val.split(args.batch)
            for i, rows in enumerate(batches_val):
                if i == 0:
                    probe = rows[:32, :INPUT].float()/255.
                start = i * args.batch
                branch = None if outcomes is None else outcomes[start:start+args.batch]
                _, own, mse = losses(evaluation, rows, args.response, branch, args.reach, args.split)
                summary.append(torch.stack([rows[:,INPUT+28], own, mse],1))
            rows = torch.cat(summary).cpu().numpy()
            assert np.isfinite(rows).all()
            metrics = {str(i):dict(zip(["nll","mse"], map(float,rows[rows[:,0]==i,1:].mean(0,dtype=np.float64))))
                       for i in range(2, 6) if np.any(rows[:, 0] == i)}
            criterion = float(rows[:,1].mean(dtype=np.float64))
            report = dict(epoch=epoch, seconds=round(time.monotonic()-t0,3), lr=lr, metrics=metrics, mean_nll=criterion)
            print(json.dumps(report),flush=True)
            with (args.out / "validation.jsonl").open("a") as f:
                print(json.dumps(report),file=f)
            if criterion < best or epoch in (4,8,12,16,24,args.epochs):
                save(f"value-{epoch}")
                best = min(best, criterion)
    with torch.no_grad():
        (args.out/"probes.json").write_text(json.dumps({
            "x":probe.cpu().tolist(), "y":evaluation(probe)[:,:outputs].cpu().tolist()
        }))


if __name__ == "__main__":
    main()
