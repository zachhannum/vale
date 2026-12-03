"""Prints one line for each run in a log of the background prototype.

Usage: python3 summarize.py bg-proto.csv
"""

import csv
import statistics
import sys
from collections import defaultdict


def main(path):
    runs = defaultdict(list)
    app_events = []
    with open(path, newline="") as f:
        for row in csv.DictReader(f):
            if row["kind"] == "app":
                app_events.append(row)
            else:
                runs[row["run"]].append(row)
    for run, rows in sorted(runs.items()):
        first, last = rows[0], rows[-1]
        steps = [r for r in rows if r["event"] == ""]
        by_state = defaultdict(list)
        for r in steps:
            by_state[r["app"]].append(float(r["step_ms"]))
        means = ", ".join(
            f"{state} {statistics.median(ms):.0f} ms x{len(ms)}"
            for state, ms in sorted(by_state.items())
        )
        events = [r["event"] for r in rows if r["event"]]
        started = next((float(r["unix_s"]) for r in rows if r["event"] == "task started"), None)
        expired = next((float(r["unix_s"]) for r in rows if r["event"] == "expired"), None)
        task = ""
        if started is not None and expired is not None:
            task = f" task ran {(expired - started) / 60:.1f} min before it expired;"
        span = (float(last["unix_s"]) - float(first["unix_s"])) / 60
        print(
            f"run {run}: {first['kind']} {first['engine']} {first['grid']}, "
            f"{span:.1f} min, battery {first['battery']} -> {last['battery']}, "
            f"thermal {first['thermal']} -> {last['thermal']};{task} "
            f"median step: {means}; events: {' | '.join(events)}"
        )
    for r in app_events:
        print(f"app {r['unix_s']}: {r['event']}")


if __name__ == "__main__":
    main(sys.argv[1])
