"""Exercise the public installer in a clean directory, without any network."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def check(directory: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="星塔 resources ") as tmp:
        game = Path(tmp)
        (game / "tools").mkdir()
        for name in ("tools/resources.py", "resources.lock.json", "LICENSE"):
            shutil.copyfile(ROOT / name, game / name)
        packs = json.loads((game / "resources.lock.json").read_text(encoding="utf-8"))["packs"]

        def run(*args, success=True):
            test = subprocess.run([sys.executable, game / "tools/resources.py", *args],
                                  cwd=game, capture_output=True, text=True)
            assert (test.returncode == 0) == success, test.stderr
            return test.stderr

        assert "Missing" in run("--check", success=False)
        damaged = game / packs["models"]["name"]
        damaged.write_bytes((directory / damaged.name).read_bytes()[:-1])
        assert "mismatch" in run("--from-dir", tmp, success=False)
        assert not (game / "models").exists()

        run("--from-dir", directory)
        run("--check")
        assert "Missing" in run("--all", "--check", success=False)
        for file in packs["test-models"]["files"]:
            assert not (game / file).exists()
        run("--all", "--from-dir", directory)
        run("--all", "--check")
        # A valid installation must not try to read an archive or touch its files.
        files = [game / f for pack in packs.values() for f in pack["files"]]
        times = [file.stat().st_mtime_ns for file in files]
        run("--all", "--from-dir", game / "absent")
        assert times == [file.stat().st_mtime_ns for file in files]
        changed = files[0]
        changed.write_bytes(b"local edits")
        assert "Modified" in run("--from-dir", directory, success=False)
        assert changed.read_bytes() == b"local edits"
        run("--repair", "--from-dir", directory)
        run("--all", "--check")
    print("Verified resource separation, checksums, offline reuse, edit protection and repair.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    check(parser.parse_args().directory.resolve())
