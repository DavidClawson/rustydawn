#!/usr/bin/env python3
"""Writes a command log that plays a campaign mission through in rustydawn,
for checking a whole mission in both engines (`compare.py --play`).

    tools/oracle/playthrough.py SCG01EA      # writes tools/oracle/playthroughs/SCG01EA.CMD

A crude player: it waits for its reinforcements (--wait), then every few
seconds selects all the player's armed units and soldiers and clicks the
enemy nearest to them, soldiers and vehicles before buildings (an attack
where it can be seen, a move towards it where it can't). It knows where
every enemy is, which a person wouldn't, but the orders it gives are
ordinary clicks. It stops when `td-headless run` reports the game over,
when it has nothing left to fight with, or at --max-ticks.

The log is built by replaying the mission from the start for each new order,
so it depends only on rustydawn's own (deterministic) simulation.
"""
import argparse
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
HEADLESS = REPO / "target" / "release" / "td-headless"
OUT = HERE / "playthroughs"

# Object listing kinds, as `td-headless run --objects` prints them, and the
# command log's names for them.
KINDS = {"UNIT": "unit", "INF": "infantry", "BLDG": "building", "AIR": "aircraft"}
# Not sent into battle: they can't fight (or, the gunboat, take orders).
UNARMED = {"MCV", "BOAT", "HARV", "LST", "TRAN", "C17", "C10", "C1", "C2", "C3", "C4",
           "C5", "C6", "C7", "C8", "C9", "CHAN", "MOEBIUS", "DELPHI", "E6"}


def state(scenario, ticks, log):
    """The objects listed after `ticks` ticks of the log, and whether the
    game is over (and who won, if the run says)."""
    log_path = OUT / f".{scenario}.partial.CMD"
    log_path.write_text("".join(log))
    run = subprocess.run(
        [str(HEADLESS), "run", scenario, str(ticks), "--objects", "--every", str(ticks + 1),
         "--commands", str(log_path)],
        capture_output=True, text=True, check=True)
    # Each tick's objects are listed before its tick line; the last tick's
    # are wanted.
    objects, listed, over = [], [], "game over" in run.stdout
    for line in run.stdout.splitlines():
        if line.startswith("  "):
            kind, name, ident, owner, center = line.split()[:5]
            if kind not in KINDS:
                continue
            x, y = (int(v) for v in center.split("=")[1].split(","))
            listed.append({"kind": kind, "name": name, "id": int(ident.split("=")[1]),
                           "owner": int(owner.split("=")[1]), "x": x, "y": y})
        elif line.startswith("tick "):
            objects, listed = listed, []
    return objects, over


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("scenario")
    parser.add_argument("--every", type=int, default=60, help="ticks between orders")
    parser.add_argument("--wait", type=int, default=0,
                        help="ticks to hold back before the first attack")
    parser.add_argument("--max-ticks", type=int, default=9000)
    parser.add_argument("--player", type=int, default=0, help="the player's house number")
    args = parser.parse_args()
    subprocess.run(["cargo", "build", "-q", "--release", "-p", "td-headless"], cwd=REPO, check=True)
    OUT.mkdir(exist_ok=True)
    scenario = args.scenario.upper()

    log = [f"# {scenario} played through by tools/oracle/playthrough.py\n"]
    tick = max(args.every, args.wait)
    while tick <= args.max_ticks:
        objects, over = state(scenario, tick, log)
        if over:
            print(f"{scenario}: game over by tick {tick}")
            break
        mine = [o for o in objects if o["owner"] == args.player
                and o["kind"] in ("UNIT", "INF") and o["name"] not in UNARMED]
        enemies = [o for o in objects if o["owner"] not in (args.player, -1)
                   and o["kind"] in ("UNIT", "INF", "BLDG", "AIR")]
        if not mine:
            print(f"{scenario}: nothing left to fight with at tick {tick}", file=sys.stderr)
            break
        if enemies:
            cx = sum(o["x"] for o in mine) / len(mine)
            cy = sum(o["y"] for o in mine) / len(mine)
            target = min(enemies, key=lambda o: (o["kind"] == "BLDG",
                                                 (o["x"] - cx) ** 2 + (o["y"] - cy) ** 2))
            log.append(f"{tick} clear\n")
            log += [f"{tick} select {KINDS[o['kind']]} {o['id']}\n" for o in mine]
            log.append(f"{tick} click {KINDS[target['kind']]} {target['id']}\n")
        tick += args.every
    else:
        print(f"{scenario}: still going at tick {args.max_ticks}", file=sys.stderr)
    (OUT / f".{scenario}.partial.CMD").unlink(missing_ok=True)
    path = OUT / f"{scenario}.CMD"
    path.write_text("".join(log))
    print(f"wrote {path.relative_to(REPO)} ({len(log) - 1} commands)")


if __name__ == "__main__":
    main()
