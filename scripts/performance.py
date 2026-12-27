"""Run the opt-in viewer workload or compare two local result files."""

import argparse
import json
import os
import platform
import subprocess
from pathlib import Path
from statistics import median


def compare(before, after):
    if before.keys() != after.keys():
        raise ValueError("metric sets differ")
    for metric, base in sorted(before.items()):
        new = after[metric]
        yield dict(metric=metric, base_median=median(base), new_median=median(new),
                   base_range=[min(base), max(base)], new_range=[min(new), max(new)],
                   change=median(new) - median(base), slower=min(new) > max(base))


def report(base, new):
    if base["settings"] != new["settings"]:
        raise ValueError("settings differ, collect matching trials")

    def columns(data):
        trials = data["trials"]
        if len(trials) < 3 or any(t.keys() != trials[0].keys() for t in trials):
            raise ValueError("need three or more complete trials")
        return {name: [t[name] for t in trials] for name in trials[0]}

    return list(compare(columns(base), columns(new)))


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def run(args):
    build = ["cargo", "test", "--locked", "--release", "--bin", "pureviewer"]
    settings = dict(workload=1, files=args.files, build=build,
                    system=platform.system(), arch=platform.machine(),
                    kernel=platform.release(), compiler=output("rustc", "-V"))
    data = dict(settings=settings, revision=output("git", "rev-parse", "HEAD"),
                dirty=bool(output("git", "status", "--porcelain")),
                delay_ms=args.delay_ms, trials=[])
    if args.trials < 3 or args.files < 256 or not 0 <= args.delay_ms <= 100:
        raise ValueError("need >=3 trials, >=256 files and 0..100 ms delay")
    env = dict(os.environ, PV_FILES=str(args.files), PV_DELAY_MS=str(args.delay_ms))
    if args.path.exists():
        raise FileExistsError(args.path)
    for _ in range(args.trials):
        raw = subprocess.check_output(
            [*build, "--", "--ignored", "--exact", "gallery_tests::performance::trial",
             "--nocapture"], text=True, env=env)
        line, = [s for s in raw.splitlines() if s.startswith("PERF ")]
        data["trials"].append(json.loads(line[5:]))
    with args.path.open("x") as f:
        json.dump(data, f, indent=2)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    commands = cli.add_subparsers(dest="action", required=True)
    capture = commands.add_parser("run")
    capture.add_argument("path", type=Path)
    capture.add_argument("--trials", type=int, default=5)
    capture.add_argument("--files", type=int, default=4096)
    capture.add_argument("--delay-ms", type=int, default=0)
    diff = commands.add_parser("compare")
    diff.add_argument("base", type=Path)
    diff.add_argument("new", type=Path)
    args = cli.parse_args()
    if args.action == "run":
        run(args)
    else:
        base = json.loads(args.base.read_text())
        new = json.loads(args.new.read_text())
        for data in [base, new]:
            print(data["revision"], "dirty" if data["dirty"] else "clean",
                  len(data["trials"]), "trials,", data["delay_ms"], "ms input delay")
        for row in report(base, new):
            print("SLOW" if row["slower"] else "    ", row["metric"],
                  row["base_median"], row["base_range"], "->",
                  row["new_median"], row["new_range"], f'({row["change"]:+})')
