#!/usr/bin/env python3
"""Prints a summary of a trace file of Vale: the spans with the most time,
the longest frames and their parts, the times of the GPU work, the GPU
time of each pass, and the changes of the thermal state. With --split N, it also prints the frame
times and the span times for N equal parts of the trace, side by side.

Usage: scripts/trace-summary.py vale-trace-1764000000.json [--top 40] [--split 4]
"""

import argparse
import json
import statistics
import sys
from collections import defaultdict


def load(path):
    """Reads the events. A file of a trace that did not stop has no end."""
    text = open(path, encoding="utf-8").read().rstrip()
    if not text.endswith("]"):
        text = text.rstrip(",") + "]"
    return json.loads(text)


def number(value):
    """A field of the trace, which can hold a number as text."""
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def event_name(event):
    args = event.get("args") or {}
    return args.get("message") or event.get("name", "?")


def spans_of(events):
    """Pairs each begin with its end on the same thread. Returns the spans
    as dicts with the name, the thread, the start, the length, the fields,
    the depth, and the time of the children, and the instant events."""
    stacks = defaultdict(list)
    spans, instants = [], []
    threads = {}
    for e in events:
        ph, tid = e.get("ph"), e.get("tid")
        if ph == "M":
            threads[tid] = (e.get("args") or {}).get("name", str(tid))
        elif ph == "B":
            stacks[tid].append(e)
        elif ph == "E":
            stack = stacks[tid]
            if not stack:
                continue
            begin = stack.pop()
            span = {
                "name": begin["name"],
                "tid": tid,
                "ts": begin["ts"],
                "dur": e["ts"] - begin["ts"],
                "args": {**(begin.get("args") or {}), **(e.get("args") or {})},
                "depth": len(stack),
                "child": 0.0,
                "children": [],
            }
            for child in begin.get("_children", []):
                span["child"] += child["dur"]
                span["children"].append(child)
            if stack:
                stack[-1].setdefault("_children", []).append(span)
            spans.append(span)
        elif ph == "i":
            instants.append(e)
    return spans, instants, threads


def text(value):
    """A text field of the trace, which can hold the quotes of its debug form."""
    return str(value).strip('"') if value is not None else "?"


def ms(us):
    return us / 1000.0


def label(span):
    fields = {k: v for k, v in span["args"].items() if k != "message"}
    if not fields:
        return span["name"]
    inner = ", ".join(f"{k}={v}" for k, v in fields.items())
    return f"{span['name']} ({inner})"


def table(spans, threads, top):
    groups = defaultdict(list)
    for s in spans:
        key = s["name"]
        if s["name"] == "gpu.op":
            key = f"gpu.op {s['args'].get('kind', '?')}"
        groups[(key, threads.get(s["tid"], s["tid"]))].append(s)
    rows = []
    for (name, thread), items in groups.items():
        durs = [s["dur"] for s in items]
        self_time = sum(s["dur"] - s["child"] for s in items)
        rows.append((sum(durs), self_time, len(items), max(durs), name, thread))
    rows.sort(reverse=True)
    print(f"{'total ms':>10} {'self ms':>10} {'count':>7} {'max ms':>9}  span [thread]")
    for total, self_time, count, worst, name, thread in rows[:top]:
        print(f"{ms(total):10.1f} {ms(self_time):10.1f} {count:7d} {ms(worst):9.1f}  {name} [{thread}]")


def tree(span, out, depth=0, least=0.5):
    out.append(f"{'  ' * depth}{ms(span['dur']):9.1f} ms  {label(span)}")
    for child in sorted(span["children"], key=lambda c: -c["dur"]):
        if ms(child["dur"]) >= least:
            tree(child, out, depth + 1, least)


def frames(spans, count):
    frames = [s for s in spans if s["name"] == "frame"]
    if not frames:
        print("No frames.")
        return
    durs = sorted(ms(s["dur"]) for s in frames)
    p = lambda q: durs[min(len(durs) - 1, int(q * len(durs)))]
    print(
        f"{len(frames)} frames: median {p(0.5):.1f} ms, p95 {p(0.95):.1f} ms, "
        f"worst {durs[-1]:.1f} ms, {sum(d > 33.4 for d in durs)} over 33 ms"
    )
    start = min(s["ts"] for s in frames)
    for s in sorted(frames, key=lambda s: -s["dur"])[:count]:
        print(f"\nFrame at {ms(s['ts'] - start) / 1000:.2f} s:")
        out = []
        tree(s, out)
        print("\n".join(out))


def gpu(instants):
    times = [e["ts"] for e in instants if event_name(e) == "line.push"]
    if len(times) > 1:
        gaps = [ms(b - a) for a, b in zip(times, times[1:])]
        texels = sum(number((e.get("args") or {}).get("texels")) or 0 for e in instants if event_name(e) == "line.push")
        print(
            f"Line pieces: {len(times)}, {texels / 1e6:.1f} M texels, "
            f"{ms(times[-1] - times[0]) / 1000:.1f} s from first to last, "
            f"gap median {statistics.median(gaps):.1f} ms, worst {max(gaps):.1f} ms"
        )
    done = [number((e.get("args") or {}).get("gpu_ms")) for e in instants if event_name(e) == "gpu.done"]
    done = [d for d in done if d is not None]
    if not done and len(times) < 2:
        print("No GPU work of a brush.")
    if done:
        print(
            f"GPU submits with stamps: {len(done)}, median {statistics.median(done):.1f} ms, "
            f"worst {max(done):.1f} ms, total {sum(done) / 1000:.1f} s"
        )


def strokes(instants, start):
    begins = [e for e in instants if event_name(e) == "stroke.begin"]
    if not begins:
        print("No strokes.")
    for e in begins:
        args = e.get("args") or {}
        print(
            f"{ms(e['ts'] - start) / 1000:8.2f} s  {args.get('tool', '?')} {args.get('mode', '?')}, "
            f"{args.get('queued', '?')} inputs queued behind it"
        )


def thermal(instants, start):
    changes = [e for e in instants if event_name(e) == "thermal"]
    if not changes:
        print("No thermal state.")
    for e in changes:
        print(f"{ms(e['ts'] - start) / 1000:8.2f} s  {text((e.get('args') or {}).get('state'))}")


def gpu_passes(instants, top):
    """The GPU time of each pass, from the timestamp queries: the time that
    the pass adds to the frame after the pass before it. A pass can run more
    than one time in a frame, and its time is the sum."""
    frames = [e.get("args") or {} for e in instants if event_name(e) == "gpu.frame"]
    if not frames:
        print("No GPU pass times. The GPU or the build has no timestamp queries.")
        return
    spans = [number(f.get("gpu_ms")) or 0.0 for f in frames]
    sums = [number(f.get("sum_ms")) or 0.0 for f in frames]
    bad = sum(int(number(f.get("bad")) or 0) for f in frames)
    dropped = max(int(number(f.get("dropped")) or 0) for f in frames)
    p = lambda v, q: sorted(v)[int(q * (len(v) - 1))]
    print(
        f"{len(frames)} frames: first to last pass median {p(spans, 0.5):.1f} ms, p95 {p(spans, 0.95):.1f} ms; "
        f"GPU work median {p(sums, 0.5):.1f} ms, p95 {p(sums, 0.95):.1f} ms; "
        f"{bad} passes with no time, {dropped} passes not timed"
    )
    per = defaultdict(list)
    counts = defaultdict(int)
    for e in instants:
        if event_name(e) != "gpu.pass":
            continue
        args = e.get("args") or {}
        name = text(args.get("pass"))
        per[name].append(number(args.get("gpu_ms")) or 0.0)
        counts[name] += int(number(args.get("count")) or 1)
    total = sum(sum(v) for v in per.values()) or 1.0
    print(f"\n{'total ms':>10} {'share':>6} {'frames':>7} {'runs':>7} {'median':>8} {'p95':>8}  pass (ms per frame)")
    for name, values in sorted(per.items(), key=lambda kv: -sum(kv[1]))[:top]:
        print(
            f"{sum(values):10.1f} {100 * sum(values) / total:5.1f}% {len(values):7d} {counts[name]:7d} "
            f"{p(values, 0.5):8.2f} {p(values, 0.95):8.2f}  {name}"
        )


def parts(spans, instants, count, top):
    """The frame times and the span times of `count` equal parts of the
    trace. A span belongs to the part of its start. The span times are in
    ms per second, so that parts with fewer frames compare."""
    start = min(s["ts"] for s in spans)
    end = max(s["ts"] + s["dur"] for s in spans)
    step = (end - start) / count
    part_of = lambda ts: min(count - 1, int((ts - start) / step)) if step > 0 else 0
    seconds = step / 1e6

    # The states of each part, in order, as "nominal>fair" when the state
    # changes in the part.
    states = [[] for _ in range(count)]
    for e in sorted((e for e in instants if event_name(e) == "thermal"), key=lambda e: e["ts"]):
        name = text((e.get("args") or {}).get("state"))
        first = part_of(e["ts"])
        states[first].append(name)
        for i in range(first + 1, count):
            states[i] = [name]
    state = [">".join(dict.fromkeys(s)) or "-" for s in states]

    frames = [[] for _ in range(count)]
    totals = defaultdict(lambda: [0.0] * count)
    for s in spans:
        i = part_of(s["ts"])
        if s["name"] == "frame":
            frames[i].append(ms(s["dur"]))
        key = s["name"]
        if key == "gpu.op":
            key = f"gpu.op {s['args'].get('kind', '?')}"
        totals[key][i] += ms(s["dur"] - s["child"])

    def median(values):
        return f"{statistics.median(values):.1f}" if values else "-"

    def p95(values):
        return f"{sorted(values)[int(0.95 * (len(values) - 1))]:.1f}" if values else "-"

    width = max([10] + [len(s) + 2 for s in state])
    row = lambda name, cells: print(f"{name:<28}" + "".join(f"{c:>{width}}" for c in cells))
    row("part", [f"{i * seconds:.0f}-{(i + 1) * seconds:.0f} s" for i in range(count)])
    row("thermal", state)
    row("frames", [str(len(f)) for f in frames])
    row("frame median ms", [median(f) for f in frames])
    row("frame p95 ms", [p95(f) for f in frames])
    row("frames over 33 ms", [str(sum(d > 33.4 for d in f)) for f in frames])
    gpu_frames = [[] for _ in range(count)]
    passes = defaultdict(lambda: [0.0] * count)
    for e in instants:
        args = e.get("args") or {}
        if event_name(e) == "gpu.frame":
            gpu_frames[part_of(e["ts"])].append(number(args.get("gpu_ms")) or 0.0)
        elif event_name(e) == "gpu.pass":
            passes[text(args.get("pass"))][part_of(e["ts"])] += number(args.get("gpu_ms")) or 0.0
    if any(gpu_frames):
        row("GPU frame median ms", [median(f) for f in gpu_frames])
        row("GPU frame p95 ms", [p95(f) for f in gpu_frames])
    if passes:
        print(f"\nGPU time of each pass, in ms per second of the part:\n")
        for name, cells in sorted(passes.items(), key=lambda kv: -sum(kv[1]))[:top]:
            row(name[:27], [f"{c / seconds:.1f}" if c else "-" for c in cells])
    print(f"\nSelf time of each span, in ms per second of the part:\n")
    ranked = sorted(totals.items(), key=lambda kv: -sum(kv[1]))[:top]
    for name, cells in ranked:
        row(name[:27], [f"{c / seconds:.1f}" if c else "-" for c in cells])


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("trace")
    parser.add_argument("--top", type=int, default=40)
    parser.add_argument("--frames", type=int, default=8, help="the count of the longest frames")
    parser.add_argument("--split", type=int, default=0, help="the count of equal parts to compare")
    args = parser.parse_args()
    events = load(args.trace)
    spans, instants, threads = spans_of(events)
    if not spans:
        sys.exit("The trace has no spans.")
    print("== Spans by total time\n")
    table(spans, threads, args.top)
    print("\n== Strokes\n")
    strokes(instants, min(s["ts"] for s in spans))
    print("\n== Thermal state\n")
    thermal(instants, min(s["ts"] for s in spans))
    print("\n== GPU\n")
    gpu(instants)
    print("\n== GPU passes\n")
    gpu_passes(instants, args.top)
    print("\n== Longest frames\n")
    frames(spans, args.frames)
    if args.split > 1:
        print(f"\n== {args.split} parts\n")
        parts(spans, instants, args.split, args.top)


if __name__ == "__main__":
    main()
