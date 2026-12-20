"""How often would a selective opponent bluff at a given public score and HP?

Fit on *different* histories to the ones used to train the example callers.
Fields 1..15 are reproducible from the scoreboard and deck. No actual hand
or filtered estimates from the speaker are required by the listener.
"""
import argparse
import json
from pathlib import Path
import struct

import numpy as np


def predict(path, x):
    with path.open("rb") as f:
        assert f.read(8) == b"TMN1\x04\0\0\0"
        for i in range(4):
            a, b = struct.unpack("<II", f.read(8))
            assert x.shape[1] == a
            bias = np.fromfile(f, "<f4", b)
            x = x @ np.fromfile(f, "<f4", a*b).reshape(a, b) + bias
            if i < 3:
                x = x.clip(min=0.)
        assert x.shape[1] == 8 and not f.read()
    return x


def selective(folder, x):
    files = sorted(folder.glob("feint-*.bin"))
    assert len(files) == 4
    z = np.stack([predict(p, x) for p in files])
    plan = x[:, 736].clip(.01, .99)
    z[:, :, :5] += np.log(plan / (1. - plan))[None, :, None]
    y = 1. / (1. + np.exp(-z.clip(-60, 60)))
    avoid = x[:, 743]
    guard = (1. - avoid) * .35
    d = ((1. - guard - avoid) * (y[:, :, 2] - y[:, :, 0])
         + guard * (y[:, :, 3] - y[:, :, 1])
         + avoid * (y[:, :, 4] - y[:, :, 0]))
    p = y.mean(0)
    return ((d.mean(0) > .003 + .15*d.std(0, ddof=1)) & (avoid <= .8) & (x[:, 736] < .92)
            & (p[:, 2] > p[:, 0] + .02) & (p[:, 3] >= p[:, 1] - .1)
            & (p[:, 2] > p[:, 4] + .02) & (p[:, 7] > p[:, 5] + .1))


def design(x):
    # The paired data use middle damage and include the empty refill at the
    # start of a turn. Restore the caller's actual HP. Recover integer fields
    # before applying thresholds, just as in the deployed listener.
    hp = np.rint(x[:, [17, 57, 97, 137]] * 6).astype(int)
    hp[:, 0] += 2
    assert hp[:, 0].min() >= 4
    low = hp[:, 2:].min(1)
    points = np.rint(x[:, [22, 62, 102, 142]] * 10).astype(int)
    deck = np.rint(x[:, 8] * 12)
    return np.column_stack((
        np.ones(len(x)), hp[:, 0] >= 5, hp[:, 0] == 6,
        hp[:, 1] >= 3, hp[:, 1] == 6, low == 3, low == 1,
        points[:, 0] >= 2, points[:, 0] >= 4, points[:, 0] >= 5, points[:, 0] >= 7,
        points[:, 1] >= 7, points[:, 2:].max(1) >= 5,
        deck >= 3, deck >= 5, deck >= 9))


def fit(x, y, decay=6.):
    a = np.zeros(x.shape[1])
    penalty = np.diag([0.] + [decay]*(len(a)-1))
    for _ in range(64):
        p = 1. / (1. + np.exp(-(x @ a)))
        g = x.T @ (p-y) + penalty @ a
        h = x.T @ ((p*(1.-p))[:, None] * x) + penalty
        step = np.linalg.solve(h, g)
        a -= step
        if abs(step).max() < 1.e-9:
            return a
    raise ValueError("Did not converge")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--train", nargs="+", type=Path, required=True)
    ap.add_argument("--val", nargs="+", type=Path, required=True)
    ap.add_argument("--models", nargs="+", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    args = ap.parse_args()
    report = {"models": [p.name for p in args.models]}
    for split in ("train","val"):
        files = getattr(args, split)
        x = np.concatenate([np.fromfile(f, "u1").reshape(-1, 864)[:, :832] for f in files])
        raw = x.astype(np.float32)/255.
        a = design(raw)
        y = np.stack([selective(model, raw) for model in args.models])
        if split == "train":
            beta = fit(a, y.mean(0))
            mean = float(y.mean())
            report["coefficients"] = beta.tolist()
        z = a @ beta
        prior = np.log(mean/(1.-mean))
        def ce(score):
            return (np.logaddexp(0., score) - y*score).mean(axis=1).tolist()
        report[split] = dict(files=[p.name for p in files], rows=len(raw),
                             selected=y.sum(1).tolist(), constant=ce(prior), conditional=ce(z))
    text = json.dumps(report, indent=2, allow_nan=False)
    print(text)
    args.out.write_text(text+"\n")


if __name__ == "__main__":
    main()
