"""Train an action likelihood for inverse play against the frozen preview.

For the same public history, compare the likelihood of what the actor said
under the actual hand and two independent hands from physical evidence.
The deployed network still takes a single hypothetical hand and uses
neither offline policy IDs nor the position of the positive example.
"""
import argparse
import copy
import json
import math
from pathlib import Path
import time

import torch
from torch.nn import functional as F

import net
import replay_rows
from train_signals import inputs
from workload import WORKERS


def forward(model, x, family, action, legal):
    # Each candidate is processed independently, with identical weights.
    n = len(x)
    raw = model(x.reshape(-1, 608)).view(n, -1, 12, 9)
    rows = raw[torch.arange(n), :, family, :].masked_fill(~legal[:, None], -1.e8)
    logp = rows.log_softmax(2).gather(2, action[:, None, None].expand(-1, rows.size(1), 1))
    positive = raw[:, 0].masked_fill(~legal[:, None], -1.e8)
    return positive, rows[:, 0].argmax(1), logp.squeeze(2)


def relative(logp):
    return logp.logsumexp(1) - logp[:, 0]


def objective(teacher, model, rows, keep, inverse):
    x, family, action, legal = inputs(rows)
    logits, _, logp = forward(model, x, family, action, legal)
    fit = -logp[:, 0]
    if inverse:
        fit = fit + inverse * relative(logp)
    weights = torch.where(family == 10, 1.,
                          torch.where((family >= 9) | (family == 0), .6, .2))
    with torch.no_grad():
        ref = teacher(x[:, :608]).view(len(x), 12, 9).masked_fill(~legal[:, None], -1.e8)
        target = ref.softmax(2)
    drift = F.kl_div(logits.log_softmax(2), target, reduction="none").sum(2)
    # The preview replaces the older all-table concealment head. Preserve
    # the behaviour of the remaining heads, including rare play styles.
    loss = (drift[:, :10].sum() + drift[:, 11].sum()) / (11 * len(x))
    return (weights * fit).sum() / weights.sum() + keep * loss


@torch.no_grad()
def evaluate(teacher, model, val, batch):
    totals = torch.zeros((12, 7), dtype=torch.float64)
    probe = None
    for rows in val.validation("cpu", batch):
        x, family, action, legal = inputs(rows)
        if probe is None:
            probe = x[:32, :608].clone()
        _, old, ref = forward(teacher, x, family, action, legal)
        _, top, logp = forward(model, x, family, action, legal)
        values = [torch.ones(len(x)), -ref[:, 0], -logp[:, 0],
                  relative(ref), relative(logp), old == action, top == action]
        totals.index_add_(0, family, torch.stack(values, dim=1).double())
    details = {}
    for i, (count, old, new, prior, inv, acc, predicted) in enumerate(totals.tolist()):
        if count:
            details[i] = dict(rows=int(count), reference_nll=old/count, nll=new/count,
                              reference_inverse=prior/count, inverse=inv/count,
                              reference_accuracy=acc/count, accuracy=predicted/count)
    # Same model selection criterion for both the CE and contrastive trials.
    score = (totals[9:, 2] + 2 * totals[9:, 4]).sum() / totals[9:, 0].sum()
    return details, score.item(), probe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--teacher", type=Path, default=Path("models/round4/research/signals.bin"))
    parser.add_argument("--epochs", type=int, default=12)
    parser.add_argument("--workers", type=int, default=min(WORKERS, 4))
    parser.add_argument("--batch", type=int, default=2048)
    parser.add_argument("--rate", type=float, default=.00012)
    parser.add_argument("--inverse", type=float, default=1.)
    parser.add_argument("--keep", type=float, default=3.)
    parser.add_argument("--seed", type=int, default=2263014)
    replay_rows.add_options(parser)
    args = parser.parse_args()
    if min(args.workers, args.batch, args.epochs) < 1 or min(args.keep, args.inverse) < 0:
        parser.error("invalid training options")
    args.out.mkdir(exist_ok=False, parents=True)
    torch.set_num_threads(args.workers)
    torch.manual_seed(args.seed)
    teacher = net.load(args.teacher, [608, 192, 128, 96, 108]).eval().requires_grad_(False)
    model = copy.deepcopy(teacher).requires_grad_(True)

    def source(split, pairs):
        return [[args.exe_dir/"reader_data", args.data/f"now-{split}.jsonl", "-",
                 str(args.workers), "pairs" if pairs else "rich"]]

    budget = args.cache_mib * 1024**2
    val = replay_rows.ReplayRows(source("dev", True), 1828, budget)
    paired = args.inverse > 0
    train = replay_rows.ReplayRows(source("train", paired), 1828 if paired else 612,
                                   budget - val.cached_bytes)
    cfg = dict(vars(args), training_rows=len(train), validation_rows=len(val),
               device="cpu", torch=torch.__version__)
    (args.out/"config.json").write_text(json.dumps(cfg, default=str, indent=2)+"\n")
    for name, data in (("validation", val), ("training", train)):
        print(name, len(data), "rows", round(data.cached_bytes/2**20, 1), "MiB cached", flush=True)
    optimizer = torch.optim.AdamW([
        {"params": model[:-1].parameters(), "scale": 1.},
        {"params": model[-1].parameters(), "scale": 6.},
    ], lr=args.rate, weight_decay=.001)
    start = time.monotonic()
    best = math.inf
    for epoch in range(1, args.epochs+1):
        model.train()
        factor = .55 + .45 * math.cos(math.pi * (epoch-1) / args.epochs)
        for group in optimizer.param_groups:
            group["lr"] = args.rate * group["scale"] * factor
        for rows in train.tensors("cpu", args.seed+epoch):
            for ids in torch.randperm(len(rows)).split(args.batch):
                loss = objective(teacher, model, rows.index_select(0, ids), args.keep, args.inverse)
                optimizer.zero_grad(set_to_none=True)
                loss.backward()
                optimizer.step()
        model.eval()
        metrics, score, probe = evaluate(teacher, model, val, args.batch)
        if not math.isfinite(score):
            raise ValueError("missing or invalid validation labels")
        row = dict(epoch=epoch, score=score, metrics=metrics, seconds=round(time.monotonic()-start, 3))
        with (args.out/"validation.jsonl").open("a") as f:
            print(json.dumps(row), file=f)
        print(epoch, "nll", round(metrics[10]["nll"], 6), "inverse",
              round(metrics[10]["inverse"], 6), "time", row["seconds"], flush=True)
        if score < best:
            best_model = copy.deepcopy(model)
            best = score
            selected = epoch
    net.export(args.out/f"contrast-{selected}.bin", best_model)
    with torch.no_grad():
        path = args.out/f"contrast-{selected}.probes.json"
        path.write_text(json.dumps(dict(x=probe.tolist(), y=best_model(probe).tolist())))


if __name__ == "__main__":
    main()
