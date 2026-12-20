"""Recognize actors who deliberately minimize clues in otherwise close choices.

Fine-tune two extra heads on small CPU replays. Keep the original ten policies
as a distillation target, so a shift towards misleading opponents does not
discard the evidence learned from ordinary players.
"""
import argparse
import copy
import json
import math
from pathlib import Path
import time

import torch
from torch import nn
from torch.nn import functional as F

import net
import replay_rows
from workload import WORKERS


def extend(teacher):
    model = copy.deepcopy(teacher)
    output = model[-1]
    layer = nn.Linear(output.in_features, 108)
    with torch.no_grad():
        ids = torch.cat([torch.arange(90), torch.arange(81, 90).repeat(2)])
        layer.weight.copy_(output.weight[ids])
        layer.bias.copy_(output.bias[ids])
    model[-1] = layer
    return model


def inputs(rows):
    family, action, minimum, stop = rows[:, :4].long().unbind(1)
    ids = torch.arange(9)[None]
    legal = (ids >= minimum[:, None]) | ((ids == 0) & (stop[:, None] == 1))
    return rows[:, 4:].float()/255., family, action, legal


def predict(model, x, legal):
    return model(x).view(len(x), -1, 9).masked_fill(~legal[:, None], -1.e8)


def current(logits, style):
    return logits[torch.arange(len(logits)), style]


def objective(teacher, model, rows, keep):
    x, family, action, legal = inputs(rows)
    y = predict(model, x, legal)
    fit = F.cross_entropy(current(y, family), action, reduction="none")
    weights = torch.where(family >= 9, 1., .15)
    with torch.no_grad():
        target = predict(teacher, x, legal).softmax(2)
    drift = F.kl_div(y[:, :10].log_softmax(2), target, reduction="batchmean")/10.
    return (weights*fit).sum()/weights.sum() + keep*drift


@torch.no_grad()
def evaluate(teacher, model, val, batch):
    totals = torch.zeros((12, 5), dtype=torch.float64)
    probe = None
    for rows in val.validation("cpu", batch):
        x, family, action, legal = inputs(rows)
        if probe is None:
            probe = x[:32].clone()
        reference = current(predict(teacher, x, legal), family.clamp_max(9))
        logits = current(predict(model, x, legal), family)
        values = [torch.ones(len(x)), F.cross_entropy(reference, action, reduction="none"),
                  F.cross_entropy(logits, action, reduction="none"),
                  reference.argmax(1) == action, logits.argmax(1) == action]
        totals.index_add_(0, family, torch.stack(values, dim=1).double())
    details = {}
    for i, (count, old, new, acc, predicted) in enumerate(totals.tolist()):
        if count:
            details[i] = dict(rows=int(count), reference_nll=old/count, nll=new/count,
                              reference_accuracy=acc/count, accuracy=predicted/count)
    return details, (totals[9:, 2].sum()/totals[9:, 0].sum()).item(), probe


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--teacher", type=Path, default=Path("models/round4/research/reader14.bin"))
    ap.add_argument("--data", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("--epochs", type=int, default=14)
    ap.add_argument("--batch", type=int, default=4096)
    ap.add_argument("--workers", type=int, default=min(4, WORKERS))
    ap.add_argument("--keep", type=float, default=4.)
    ap.add_argument("--rate", type=float, default=.00015)
    ap.add_argument("--seed", type=int, default=990641)
    replay_rows.add_options(ap)
    args = ap.parse_args()
    if min(args.epochs, args.batch, args.workers) < 1 or args.keep < 0 or args.rate <= 0:
        ap.error("invalid optimization settings")
    torch.set_num_threads(args.workers)
    torch.manual_seed(args.seed)
    teacher = net.load(args.teacher, [608, 192, 128, 96, 90]).eval()
    model = extend(teacher)

    def source(name):
        return [[args.exe_dir/"reader_data", args.data/f"signals-{name}.jsonl", "-",
                 str(args.workers), "rich"]]

    train, val = replay_rows.datasets(args, source("train"), source("test"), 612)
    args.out.mkdir(parents=True, exist_ok=False)
    cfg = dict(vars(args), training_rows=len(train), validation_rows=len(val),
               device="cpu", torch=torch.__version__, data="signals")
    (args.out/"config.json").write_text(json.dumps(cfg, default=str, indent=2)+"\n")
    optimizer = torch.optim.AdamW([
        {"params": model[:-1].parameters(), "scale": 1.},
        {"params": model[-1].parameters(), "scale": 10.},
    ], lr=args.rate, weight_decay=0.001)
    start = time.monotonic()
    best = math.inf
    for epoch in range(1, args.epochs+1):
        model.train()
        factor = .55 + .45*math.cos(math.pi*(epoch-1)/args.epochs)
        for group in optimizer.param_groups:
            group["lr"] = args.rate * group["scale"] * factor
        for rows in train.tensors("cpu", args.seed+epoch):
            for ids in torch.randperm(len(rows)).split(args.batch):
                loss = objective(teacher, model, rows.index_select(0, ids), args.keep)
                optimizer.zero_grad(set_to_none=True)
                loss.backward()
                optimizer.step()
        model.eval()
        metrics, nll, probe = evaluate(teacher, model, val, args.batch)
        if not math.isfinite(nll):
            raise ValueError("missing or invalid validation labels")
        row = dict(epoch=epoch, nll=nll, metrics=metrics, seconds=round(time.monotonic()-start, 3))
        with (args.out/"validation.jsonl").open("a") as f:
            print(json.dumps(row), file=f)
        print(epoch, "nll", round(nll, 6), "time", row["seconds"], flush=True)
        if nll < best:
            best_model = copy.deepcopy(model)
            best = nll
            selected = epoch
    net.export(args.out/f"signals-{selected}.bin", best_model)
    with torch.no_grad():
        path = args.out/f"signals-{selected}.probes.json"
        path.write_text(json.dumps(dict(x=probe.tolist(), y=best_model(probe).tolist())))


if __name__ == "__main__":
    main()
