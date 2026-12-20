"""Train from the encoder's stdout without a persistent tensor file.

Only the compact action histories need to survive a run. Cache losslessly
compressed chunks in RAM, within a shared budget for train and validation.
If a set does not fit, stream it again on demand. No scratch files or swap-
sized allocations are required by the data loader.
"""
from contextlib import closing
import subprocess
import zlib

import numpy as np


class ReplayRows:
    def __init__(self, commands, columns, cache_bytes, chunk_rows=4096):
        if columns <= 0 or chunk_rows <= 0 or cache_bytes < 0:
            raise ValueError("invalid feature dimensions or cache budget")
        self.commands = list(commands)
        self.columns = columns
        self.chunk_rows = chunk_rows
        self.size = self.cached_bytes = 0
        self.chunks = [] if cache_bytes else None
        for raw in self._encode():
            self.size += len(raw) // columns
            if self.chunks is None:
                continue
            packed = zlib.compress(raw, 1)
            if self.cached_bytes + len(packed) > cache_bytes:
                self.chunks = None
                self.cached_bytes = 0
            else:
                self.chunks.append(packed)
                self.cached_bytes += len(packed)
        if not self.size:
            raise ValueError("empty replay set")

    def __len__(self):
        return self.size

    def _encode(self):
        for command in self.commands:
            with subprocess.Popen(command, stdout=subprocess.PIPE) as proc:
                try:
                    while raw := proc.stdout.read(self.chunk_rows * self.columns):
                        if len(raw) % self.columns:
                            raise ValueError(f"truncated row from {command[0]}")
                        yield raw
                    if proc.wait():
                        raise subprocess.CalledProcessError(proc.returncode, command)
                finally:
                    if proc.poll() is None:
                        proc.terminate()

    def _raw(self, seed):
        if self.chunks is None:
            yield from self._encode()
        else:
            indices = np.arange(len(self.chunks))
            if seed is not None:
                np.random.default_rng(seed).shuffle(indices)
            for i in indices:
                yield zlib.decompress(self.chunks[i])

    def arrays(self, seed=None, group=16):
        """Mix independently shuffled chunks before the per-row permutation."""
        if group <= 0:
            raise ValueError("empty group")
        buffer = bytearray()
        seen = 0
        with closing(self._raw(seed)) as stream:
            for part in stream:
                buffer.extend(part)
                seen += len(part) // self.columns
                if len(buffer) >= self.chunk_rows * group * self.columns:
                    yield np.frombuffer(buffer, np.uint8).reshape(-1, self.columns)
                    buffer = bytearray()
        if seen != self.size:
            raise ValueError("replay set changed during training")
        if buffer:
            yield np.frombuffer(buffer, np.uint8).reshape(-1, self.columns)

    def tensors(self, device, seed=None):
        import torch
        for arr in self.arrays(seed):
            yield torch.from_numpy(arr).to(device)

    def validation(self, device, batch):
        for tensor in self.tensors(device):
            yield from tensor.split(batch)


def add_options(parser):
    from pathlib import Path
    parser.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"),
                        help="directory containing the Rust replay encoders")
    parser.add_argument("--cache-mib", type=int, default=2048,
                        help="combined in-memory compressed replay cache, 0 to re-encode each epoch")


def datasets(args, train, validation, columns):
    budget = args.cache_mib * 1024**2
    val = ReplayRows(validation, columns, budget)
    rows = ReplayRows(train, columns, budget - val.cached_bytes)
    for label, data in (("train", rows), ("val", val)):
        how = (f"{data.cached_bytes / 1024**2:.1f} MiB in RAM" if data.chunks is not None
               else "replay per epoch")
        print(f"{label} {len(data)} rows, {how}", flush=True)
    return rows, val
