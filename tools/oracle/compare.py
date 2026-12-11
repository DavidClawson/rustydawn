#!/usr/bin/env python3
"""Runs scenarios in both rustydawn (`td-headless run`) and the real game
(tools/oracle/run.sh) and reports, per scenario, the first tick where they differ.

    tools/oracle/compare.py                    # tick 0 of every campaign scenario
    tools/oracle/compare.py --ticks 30 SCG01EA # the first 30 ticks of one

A test map (a path ending .INI) with a command log beside it (the same name
ending .CMD) is played with those commands in both engines. With --play, a
campaign mission is played with its log from playthroughs/ (see
playthrough.py). With --commands FILE, one scenario is played with that log,
such as one recorded in td-game:

    tools/oracle/compare.py --ticks 3000 --commands orders.cmd SCG01EA

A tick matches when its line (object count, both random generators and the
object digest) and its object listing are identical. With --sounds, the
sounds and announcements each tick must match too (what rustydawn adds for
the classic game, which the DLL leaves to its client, is set aside: quiet
replies, and the announcement at the end). Exits non-zero if any scenario
differs. Needs RUSTYDAWN_TD_DATA (see README.md).
"""
import argparse
import difflib
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
HEADLESS = REPO / "target" / "release" / "td-headless"
OUT = REPO / "target" / "oracle" / "compare"


def ticks_of(text):
    """{tick: (tick line, [object lines])} from a run's output."""
    ticks, objects = {}, []
    for line in text.splitlines():
        if line.startswith("  "):
            objects.append(line)
        elif line.startswith("tick "):
            ticks[int(line.split()[1])] = (line, objects)
            objects = []
    return ticks


def sounds_of(text):
    """{tick: sorted sound and speech lines} from a run's output, without the
    classic game's own: quiet replies, and speech the same tick the announcer
    is stopped (the end of the mission)."""
    events, stopped = {}, set()
    for line in text.splitlines():
        words = line.split()
        if len(words) >= 3 and words[0] == "#" and words[1] in ("sound", "speech"):
            events.setdefault(int(words[2]), []).append(" ".join([words[1]] + words[3:]))
        elif len(words) == 3 and words[:2] == ["#", "stop-speaking"]:
            stopped.add(int(words[2]))
    return {tick: sorted(e for e in lines if not (tick in stopped and e.startswith("speech")))
            for tick, lines in events.items()}


def compare(name, ticks, every, play=False, sounds=False, commands=None):
    args = [name, str(ticks), "--objects", "--every", str(every)]
    if sounds:
        args.append("--sounds")
    # A test map's command log, if it has one, sits beside it as NAME.CMD.
    log = Path(name).with_suffix(".CMD")
    if commands:
        args += ["--commands", str(Path(commands).resolve())]
    elif name.upper().endswith(".INI") and log.exists():
        args += ["--commands", str(log)]
    elif play:
        log = HERE / "playthroughs" / f"{name.upper()}.CMD"
        if not log.exists():
            return f"no play-through log {log}"
        args += ["--commands", str(log)]
    ours = subprocess.run([str(HEADLESS), "run", *args], capture_output=True, text=True)
    real = subprocess.run([str(HERE / "run.sh"), *args], capture_output=True, text=True)
    stem = Path(name).stem.upper()
    (OUT / f"{stem}.ours").write_text(ours.stdout + ours.stderr)
    (OUT / f"{stem}.oracle").write_text(real.stdout + real.stderr)
    if ours.returncode != 0 or real.returncode != 0:
        return f"run failed (rustydawn {ours.returncode}, oracle {real.returncode}); see {OUT}"
    a, b = ticks_of(real.stdout), ticks_of(ours.stdout)
    for tick in sorted(set(a) | set(b)):
        if a.get(tick) == b.get(tick):
            continue
        if tick not in a or tick not in b:
            return f"tick {tick} only in {'rustydawn' if tick in b else 'the oracle'}"
        (line_a, objs_a), (line_b, objs_b) = a[tick], b[tick]
        report = [f"first difference at tick {tick}", f"  oracle:    {line_a}", f"  rustydawn: {line_b}"]
        diff = [d for d in difflib.unified_diff(objs_a, objs_b, "oracle", "rustydawn", n=0, lineterm="")
                if d.startswith(("-  ", "+  "))]
        report += ["  " + d for d in diff[:12]]
        if len(diff) > 12:
            report.append(f"  ... {len(diff) - 12} more object lines differ")
        return "\n".join(report)
    if sounds:
        a, b = sounds_of(real.stdout), sounds_of(ours.stdout)
        for tick in sorted(set(a) | set(b)):
            if a.get(tick, []) != b.get(tick, []):
                return (f"sounds differ at tick {tick}\n  oracle:    {a.get(tick, [])}\n"
                        f"  rustydawn: {b.get(tick, [])}")
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("scenarios", nargs="*",
                        help="campaign names (SCG01EA) or .INI paths; default: every campaign "
                             "scenario and every test scenario in tools/oracle/scenarios")
    parser.add_argument("--ticks", type=int, default=0)
    parser.add_argument("--every", type=int, default=1)
    parser.add_argument("--play", action="store_true",
                        help="play campaign missions with their logs from playthroughs/")
    parser.add_argument("--sounds", action="store_true",
                        help="compare the sounds and announcements too")
    parser.add_argument("--commands", metavar="FILE",
                        help="play this command log (one scenario only), e.g. one recorded "
                             "with td-game --record")
    args = parser.parse_args()
    if args.commands and len(args.scenarios) != 1:
        sys.exit("--commands needs exactly one scenario")
    if "RUSTYDAWN_TD_DATA" not in os.environ:
        sys.exit("set RUSTYDAWN_TD_DATA to .../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN")

    subprocess.run(["cargo", "build", "-q", "--release", "-p", "td-headless",
                    "--manifest-path", str(REPO / "Cargo.toml")], check=True)
    OUT.mkdir(parents=True, exist_ok=True)
    scenarios = args.scenarios or (subprocess.run(
        [str(HEADLESS), "map", "list", "--campaign"], capture_output=True, text=True, check=True
    ).stdout.split() + sorted(str(p) for p in (HERE / "scenarios").glob("*.INI")))

    differing = 0
    for name in scenarios:
        if not name.upper().endswith(".INI"):
            name = name.upper()
        problem = compare(name, args.ticks, args.every, args.play, args.sounds, args.commands)
        if problem:
            differing += 1
            print(f"== {name}: {problem}")
    print(f"{len(scenarios) - differing} of {len(scenarios)} scenarios match the oracle "
          f"through tick {args.ticks} (outputs in {OUT})")
    sys.exit(1 if differing else 0)


if __name__ == "__main__":
    main()
