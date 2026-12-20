"""Optional shared CPU limit for local research commands.

    python3 training/round4/workload.py <program> [arguments ...]

Each invocation uses the same CPUs, so concurrent experiments share the
limit. This never changes the server's scheduling or global OS settings.
"""
import os
import shutil
import sys


def worker_count():
    limit = max(1, min(8, (os.cpu_count() or 1) // 3))
    if hasattr(os, "sched_getaffinity"):
        limit = min(limit, len(os.sched_getaffinity(0)))
    return limit


WORKERS = worker_count()


def main():
    cmd = sys.argv[1:]
    if not cmd:
        raise SystemExit(__doc__)
    if hasattr(os, "sched_setaffinity"):
        cpus = sorted(os.sched_getaffinity(0))[-WORKERS:]
        os.sched_setaffinity(0, cpus)
    if hasattr(os, "nice"):
        os.nice(19)
    if hasattr(os, "SCHED_IDLE"):
        os.sched_setscheduler(0, os.SCHED_IDLE, os.sched_param(0))
    if sys.platform == "linux" and shutil.which("ionice"):
        cmd = ["ionice", "-c", "3", "--", *cmd]
    for var in ("OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "OMP_NUM_THREADS"):
        os.environ[var] = "1"
    os.environ.setdefault("CARGO_BUILD_JOBS", str(min(4, WORKERS)))
    os.execvp(cmd[0], cmd)


if __name__ == "__main__":
    main()
