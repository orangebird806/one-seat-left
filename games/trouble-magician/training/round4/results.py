"""Buffer compact league scores until success. Optional restart cache on tmpfs."""
from contextlib import contextmanager
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile


class Restart:
    """Reuse complete batches only with the same executable, inputs and job.

    No cache is created by default. The directory is deliberately opt-in:
    when provided it should be a private, temporary directory on a RAM disk.
    """
    def __init__(self, exe, env):
        self.saved = set()
        base = os.environ.get("MAGICIAN_EVAL_SCRATCH")
        self.root = None
        if not base:
            return
        folder = Path(base)
        if not folder.is_dir():
            raise ValueError("MAGICIAN_EVAL_SCRATCH must be an existing private directory")
        settings = {k: v for k, v in env.items() if k.startswith("TM_")}
        digest = hashlib.sha256(json.dumps(settings, sort_keys=True).encode())
        paths = {Path(exe), Path(__file__), *Path("models").glob("nn-round[123]/*.json")}
        for value in settings.values():
            paths.update(p for s in value.split(os.pathsep) if (p := Path(s)).is_file())
        for path in sorted(paths):
            digest.update(str(path).encode()+b"\0")
            digest.update(hashlib.sha256(path.read_bytes()).digest())
        self.root = folder/digest.hexdigest()
        self.root.mkdir(exist_ok=True)

    def batch(self, job, compute):
        if self.root is None:
            return compute()
        key = json.dumps(job, sort_keys=True, allow_nan=False).encode()
        path = self.root/(hashlib.sha256(key).hexdigest()+".gz")
        self.saved.add(path)
        if path.exists():
            return gzip.decompress(path.read_bytes())
        raw = compute()
        with tempfile.NamedTemporaryFile(dir=self.root, delete=False) as tmp:
            tmp.write(gzip.compress(raw, compresslevel=2, mtime=0))
        os.replace(tmp.name, path)
        return raw

    def clear(self):
        for path in self.saved:
            path.unlink(missing_ok=True)
        self.saved.clear()


@contextmanager
def records(path):
    """Small gzip output, exclusive create only after the whole batch succeeds."""
    if path.exists():
        raise FileExistsError(path)
    raw = io.BytesIO()
    with gzip.open(raw, "xt", encoding="utf-8", newline="\n", compresslevel=5) as f:
        yield f
    with path.open("xb") as out:
        out.write(raw.getbuffer())


@contextmanager
def league(exe, path, env=None):
    cache = Restart(exe, os.environ if env is None else env)
    with records(path) as out, subprocess.Popen(
            [exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as arena:
        def play(job):
            def compute():
                arena.stdin.write(json.dumps(job).encode()+b"\n")
                arena.stdin.flush()
                line = arena.stdout.readline()
                if not line.endswith(b"\n"):
                    raise RuntimeError("arena did not finish the current batch")
                return line
            row = json.loads(cache.batch(job, compute))
            if row["job"] != job:
                raise ValueError("arena batch mismatch")
            return row
        yield out, play
        arena.stdin.close()
        if arena.wait(timeout=30):
            raise RuntimeError("arena failed")
    cache.clear()
