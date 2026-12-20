"""Compare compact replays and piped examples to the original binary formats."""
import argparse
from workload import WORKERS
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from corpus import SOURCES, record
from replay_rows import ReplayRows


def compare(command, columns, root):
    path = root / "expected.bin"
    subprocess.run([path if part == "-" else part for part in command], check=True)
    expected = path.read_bytes()
    path.unlink()
    data = ReplayRows([command], columns, 4*1024**2, chunk_rows=128)
    assert data.cached_bytes > 0
    assert b"".join(a.tobytes() for a in data.arrays()) == expected
    print(f"{Path(command[0]).name}, {len(data)} rows, {len(expected)} bytes verified")
    return expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"))
    parser.add_argument("--workers", type=int, default=WORKERS)
    args = parser.parse_args()
    args.limit = 12
    with TemporaryDirectory() as directory:
        args.out = root = Path(directory)
        exe = args.exe_dir
        for name in ("four-test", "pop-test"):
            args.handoffs = False
            record(args, name, SOURCES[name])
            replay = root/f"{name}.jsonl"
            original = replay.read_bytes()
            assert original and not replay.with_suffix(".bin").exists()
            replay.unlink()
            args.handoffs = True
            record(args, name, SOURCES[name])
            assert original == replay.read_bytes()
        for mode, columns in (("basic",212), ("extended",324), ("detailed",484),
                              ("rich",612), ("informed",740), ("sequential",870), ("pairs",1828)):
            encoded = compare([exe/"reader_data", root/"four-test.jsonl", "-", str(args.workers), mode],
                              columns, root)
            if mode == "rich":
                actual = encoded
            elif mode == "pairs":
                # Substitution of the actual viewer hand must reconstruct
                # exactly the original actor's action model features.
                assert b"".join(encoded[i:i+612] for i in range(0, len(encoded), columns)) == actual
        for flag, columns in (("--all",864), ("--reach",736), ("--split",976)):
            compare([exe/"aware_data", flag, "-", root/"four-test"], columns, root)
        observer = Path("models/round4/research/reader14.bin")
        for flags, columns in (([], 880), (["--timeline"], 1904),
                               (["--context", "1.5", "0.9", "0.025", "0.01"], 880)):
            compare([exe/"calibration_data", observer, "-", str(args.workers), "0",
                     *flags, root/"four-test.jsonl", root/"pop-test.jsonl"], columns, root)
        for flag, columns in (("--static",736), ("--reach",768)):
            compare([exe/"population_data", "neutral", root/"pop-test", "-", flag], columns, root)
            compare([exe/"population_data", "neutral", root/"pop-test", "-", flag, "--split"],
                    columns+240, root)


if __name__ == "__main__":
    main()
