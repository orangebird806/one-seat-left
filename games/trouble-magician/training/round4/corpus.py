"""Reproduce self-play and the final observer splits using the frozen teachers.

Run from the project root. The destination is separate from the runtime weights.
Recording a subset for a smoke test does not require a GPU.
"""
import argparse
from workload import WORKERS
from dataclasses import dataclass
from itertools import islice
import json
import os
from pathlib import Path
import subprocess

TEACHERS = Path("models/round4/research")


@dataclass(frozen=True)
class Source:
    seed: int
    games: int
    mode: str = ""
    program: str = "record_search"


SOURCES = {
    "league": Source(1000000000, 280000, program="record_league"),
    "readers": Source(1100000000, 240000, program="record_readers"),
    "turns": Source(1200000000, 160000, "search", "record_readers"),
    "stage3-test": Source(1300000000, 6000),
    "stage3-train": Source(1300100000, 150000),
    "four-test": Source(1400000000, 4800, "four"),
    "four-train": Source(1400100000, 96000, "four"),
    "q5-test": Source(1450000000, 5400, "specialist"),
    "q5-train": Source(1450100000, 118000, "specialist"),
    "general-test": Source(1480000000, 5400, "generalist"),
    "general-train": Source(1480100000, 96000, "generalist"),
    "pop-test": Source(1520000000, 5400, "population"),
    "pop-train": Source(1520100000, 216000, "population"),
    "q6-test": Source(1570000000, 6800, "adaptive"),
    "q6-train": Source(1570100000, 135000, "adaptive"),
    "advanced-test": Source(1610000000, 6600, "advanced"),
    "advanced-train": Source(1610100000, 70000, "advanced"),
    "q7-test": Source(1650000000, 6400, "vanguard"),
    "q7-train": Source(1650100000, 36400, "vanguard"),
    "signals-test": Source(1790000000, 2400, "signals"),
    "signals-train": Source(1790100000, 16000, "signals"),
}
HELD_OUT = {
    "audit-league": Source(1710000000, 30000, "four", "record_league"),
    "audit-specialist": Source(1700000000, 70000, "specialist"),
}
TEACHER_MAP = {
    "four": dict(OBSERVER3="reader3", VALUE2="value3"),
    "specialist": dict(OBSERVER="reader4", OBSERVER3="reader5", FOUR_B="val4b", FOUR_C="four-c"),
    "generalist": dict(OBSERVER="reader3", OBSERVER3="reader6", VALUE2="value3",
                       WIDE="wide2", MULTI="multi1"),
    "adaptive": dict(OBSERVER="reader12p", OBSERVER3="reader11", AWARE="aware3",
                     REACH="reach3", FOUR_C="four-c"),
    "advanced": dict(OBSERVER="reader6", OBSERVER3="readerG2", MULTI="multi2",
                     MULTI_ALT="tdmulti1", STAKES="base-td1"),
    "vanguard": dict(OBSERVER="reader13", OBSERVER3="reader14", REACH="static4",
                     PROFILES="fprofiles1", ADAPTIVE="wfield1", CALIBRATION="correct3",
                     FOUR_C="four-c"),
    "signals": dict(OBSERVER3="reader14", REACH="static5",
                    PROFILES="fprofiles1", ADAPTIVE="wfield1", CALIBRATION="correct3"),
    "population": dict(OBSERVER="reader5", AWARE="aware2", FOUR_C="four-c", WIDE="wide2"),
}


def record(args, name, source):
    env = {k:v for k,v in os.environ.items() if not k.startswith("TM_")}
    for key, stem in TEACHER_MAP.get(source.mode, {}).items():
        env["TM_"+key] = str(TEACHERS / (stem+".bin"))
    if source.mode in ("vanguard", "signals"):
        caller = "shout4" if source.mode == "signals" else "shout2"
        nets = sorted((TEACHERS / caller).glob("feint-*.bin"))
        assert len(nets) == 4
        env["TM_FEINTS"] = os.pathsep.join(map(str, nets))
    size = min(args.limit or source.games, source.games)
    target = args.out / name
    if source.program != "record_search":
        target = target.with_suffix(".jsonl")
    cmd = [args.exe_dir/source.program, target, str(source.seed), str(size),
           str(min(size,args.workers))]
    if source.mode:
        cmd.append(source.mode)
    if source.program == "record_search" and args.handoffs:
        cmd.append("--handoffs")
    print(" ".join(map(str,cmd)), flush=True)
    subprocess.run(cmd, env=env, check=True)


TRAIN4 = [("league",0,208000), ("readers",0,112000), ("turns",6000,120000),
          ("stage3-train",0,150000), ("four-train",0,48000)]
TRAIN_GENERAL = [("league",0,96000), ("readers",0,52000), ("turns",6000,54000),
                 ("stage3-train",0,144000), ("general-train",0,30000)]
VALIDATION = [("league",272000,280000), ("readers",120000,126000),
              ("turns",0,6000), ("stage3-test",0,6000)]


def select(root, chunks, four, families=False):
    for name, start, stop in chunks:
        with (root / (name+".jsonl")).open("rb") as stream:
            count = 0
            for i, line in enumerate(islice(stream, start, stop), start):
                rec = json.loads(line)
                if rec["seed"] != SOURCES[name].seed+i:
                    raise ValueError(f"unexpected seed in {name}, line {i+1}")
                if (len(rec["styles"]) == 4) == four:
                    # These labels determine training heads only. A player
                    # at inference has to infer the family from public play.
                    if families:
                        def refine(k):
                            if 8 <= k <= 10:
                                return 22
                            if 16 <= k <= 21 and name.startswith(("q6-", "q7-", "advanced-")):
                                return 23
                            return k
                        rec["styles"] = list(map(refine, rec["styles"]))
                        line = (json.dumps(rec, separators=(",", ":"))+"\n").encode()
                    yield line
                count += 1
            if count != stop-start:
                raise ValueError(f"incomplete input {name}")


def split(root, name):
    families = name in ("families", "recent", "final4")
    if name == "families":
        name = "league13"
    four = name not in ("multiread","general2","general3")
    valid = VALIDATION + ([("four-test",0,4800)] if four else [("general-test",0,5400)])
    if name in ("league11", "league13", "broad", "recent", "final4"):
        valid += [("q5-test",0,5400)]
    if name in ("league11","league13","recent","final4"):
        valid += [("pop-test",0,5400)]
    if name in ("league13","recent","final4"):
        valid += [("q6-test",0,6800)]
    if name in ("recent","final4"):
        valid += [("q7-test",0,6400)]
    if name == "general3":
        valid += [("advanced-test",0,6600)]
    yield "val", select(root,valid,four,families)

    def train():
        source = select(root,TRAIN4 if four else TRAIN_GENERAL, four, families)
        if name == "recent":
            yield from islice(source,0,None,4)
            yield from select(root, [("q5-train",0,76000),("pop-train",0,82000),
                                     ("q6-train",0,87000)], True, True)
        elif name == "final4":
            yield from islice(source,0,None,6)
            yield from select(root, [("q5-train",0,48000),("pop-train",128000,204000),
                                     ("q6-train",88000,135000),("q7-train",0,36400)], True, True)
        elif name == "general3":
            yield from islice(source,0,None,2)
            yield from select(root,[("general-train",30000,96000),("advanced-train",0,70000)],False)
        elif name == "league13":
            yield from islice(source,0,None,4)
            yield from select(root,[("q5-train",0,118000),("pop-train",0,104000),("q6-train",0,39000)],True,families)
        elif name == "league11":
            yield from islice(source,0,None,2)
            yield from select(root, [("pop-train",0,59800), ("q5-train",0,118000)], True)
        else:
            yield from source
            if name == "general2":
                yield from select(root,[("general-train",30000,96000)],False)
            if name == "broad":
                yield from select(root, [("q5-train",0,60000)], True)
    yield "train", train()


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("name", choices=[*SOURCES,*HELD_OUT,"record-all","dedicated","broad","league11","league13","families",
                                      "recent","final4","multiread","general2","general3"])
    cli.add_argument("--out", type=Path, required=True)
    cli.add_argument("--exe-dir", type=Path, default=Path("target/release/examples"))
    cli.add_argument("--workers", type=int, default=WORKERS)
    cli.add_argument("--handoffs", action="store_true",
                     help="also save turn boundaries for the value trainer (off for action training)")
    cli.add_argument("--limit", type=int, help="quick check of the first N full matches per source")
    cli.add_argument("--encode", choices=["rich","informed","four","detailed","sequential"],
                     help="explicitly materialize large tensors for legacy training instead of piping")
    args = cli.parse_args()
    if args.workers < 1 or (args.limit is not None and args.limit < 1):
        cli.error("counts must be positive")
    args.out.mkdir(parents=True,exist_ok=True)
    if args.name == "record-all":
        for name, src in SOURCES.items():
            record(args,name,src)
    elif args.name in SOURCES or args.name in HELD_OUT:
        record(args,args.name,(SOURCES | HELD_OUT)[args.name])
    else:
        folder = args.out / args.name
        folder.mkdir()
        for part, records in split(args.out,args.name):
            path = folder / f"{part}.jsonl"
            with path.open("xb") as fp:
                fp.writelines(records)
            if args.encode:
                subprocess.run([args.exe_dir/"reader_data", path, folder/f"reader_{part}.bin",
                                str(args.workers),args.encode], check=True)


if __name__ == "__main__":
    main()
