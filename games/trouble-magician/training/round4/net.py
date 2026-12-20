"""Small portable ReLU networks. Rust consumes input-major little-endian f32."""
import struct

import torch
from torch import nn


def mlp(widths, normalize=False):
    layers = []
    for a, b in zip(widths, widths[1:]):
        if layers:
            if normalize:
                layers.append(nn.BatchNorm1d(a))
            layers.append(nn.ReLU())
        layers.append(nn.Linear(a, b))
    return nn.Sequential(*layers)


@torch.no_grad()
def load(path, widths):
    """Read a fixed architecture from a Rust export, including folded BN."""
    import numpy as np
    model = mlp(widths)
    with path.open("rb") as f:
        if f.read(8) != struct.pack("<4sI", b"TMN1", len(widths)-1):
            raise ValueError("unsupported network")
        for layer in model:
            if not isinstance(layer, nn.Linear):
                continue
            n, m = layer.in_features, layer.out_features
            if f.read(8) != struct.pack("<II", n, m):
                raise ValueError("network dimensions changed")
            raw = np.fromfile(f, "<f4", (n+1)*m).reshape(n+1, m)
            if not np.isfinite(raw).all():
                raise ValueError("invalid network weights")
            layer.bias.copy_(torch.from_numpy(raw[0]))
            layer.weight.copy_(torch.from_numpy(raw[1:].T))
        if f.read(1):
            raise ValueError("trailing bytes in network")
    return model


@torch.no_grad()
def export(path, model):
    layers = []
    for layer in model:
        if isinstance(layer, nn.Linear):
            layers.append(layer)
        elif isinstance(layer, nn.BatchNorm1d):
            if layer.training:
                raise ValueError("Batch normalization must be frozen before export")
            layers[-1] = torch.nn.utils.fusion.fuse_linear_bn_eval(layers[-1], layer)
        elif not isinstance(layer, nn.ReLU):
            raise ValueError(f"Unknown inference layer {layer}")
    with path.open("xb") as f:
        f.write(b"TMN1")
        f.write(struct.pack("<I", len(layers)))
        for layer in layers:
            f.write(struct.pack("<II", layer.in_features, layer.out_features))
            for param in (layer.bias, layer.weight.T):
                assert torch.isfinite(param).all()
                f.write(param.cpu().numpy().astype("<f4", copy=False).tobytes(order="C"))
