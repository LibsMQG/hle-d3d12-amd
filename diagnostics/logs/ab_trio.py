# Author: libs (hle-d3d12-amd)
"""A `HLE_AB=<s>,<A>,<B>` run read as three sides of one run: the phases go off, A, off, A and B (bits 0, 1, 2, 3; a lever of two
stages, where B alone is as off, or a lever of two modes). Per phase the frames and how uneven they come, the title's waits at
presents, the submitting thread, the list calls, the pass over the heap's views, the processor and the card; then each phase of
either side against the mean of the off phases right before and after it, and, as a control, each off phase against the off phases
two before and two after (the noise: it should say nothing). With one switch (bits 0 and 1) there is only `A`. Lines count in a
phase from 5 s after its start, or from 3 s in phases under 18 s. Read only.

Usage: python -I ab_trio.py <log> <first phase> <last phase> [off,A,B: the names of the sides]"""
import re
import statistics
import sys
from datetime import datetime, timedelta

sys.stdout.reconfigure(encoding="utf-8")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PHASE = re.compile(r"A/B phase (\d+) bits (\d+) on \[([^\]]*)\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws")
N = r"([\d.]+)"
RECORD = re.compile(rf"recording per frame \(\d+ frames\): {N} list calls {N} ms \(all recording\s+threads\)")
THIN = re.compile(rf"list calls translated by threads of ours per frame \(HLE_THIN\): {N} in {N} ms")
LINE = re.compile(rf"that thread worked {N} ms; threads of the title waited {N} ms for room in the line, {N} ms at presents")
STOOD = re.compile(rf"the submitting lane stood at lists still being translated, per frame \(diagnostics\): {N} times, {N} ms")
PASS = re.compile(rf"the pass over the heap's views per frame: {N} ms looking at slots, {N} their copies' spans and refreshes, {N} textures;.*?{N} ms waited for at the lists' close")
WIDE = re.compile(rf"the heap's views on several threads, per frame.*?: {N} passes ahead .*? over {N} slots, {N} of them to look at again, {N} ms; {N} passes a list waited for, {N} of them behind one ahead, over {N} slots, {N} ms")
EACH = re.compile(r"frame times: .*?each: ([\d ]+)")
USUAL = re.compile(rf"usual frame \(the mean of \d+ not long\): {N} ms .*?submit thread: at work {N} ms")
CPU = re.compile(r"process: (\d+) user (\d+) kernel ms")
CARD = re.compile(rf"card: idle {N} ms \({N} behind us\).*?all other lists {N} ms in (\d+)")
PIPE = re.compile(rf"pipelines: {N} made, {N} loaded, {N} ms waited")
KEYS = (
    ("mean", "frame mean ms", 2),
    ("median", "frame median ms", 2),
    ("p90", "frame p90 ms", 2),
    ("usual", "usual frame ms (long ones left out)", 2),
    ("step", "from a frame to the next, ms (uneven)", 2),
    ("short", "frames under 36 ms, %", 1),
    ("present", "title waited at presents ms", 2),
    ("work", "submit thread worked ms", 2),
    ("stood", "submit stood at untranslated lists ms", 2),
    ("close", "lists' close waited for the pass ms", 2),
    ("pass", "the pass a list waits for, ms", 2),
    ("slots", "its slots", 0),
    ("aheadms", "the pass ahead, ms", 2),
    ("aheadslots", "its slots (ahead)", 0),
    ("again", "of them to look at again", 0),
    ("calls", "list calls a frame", 0),
    ("thin", "list calls translated, ms (all threads)", 1),
    ("percall", "list calls: us a call", 3),
    ("cpu", "process processor a frame ms", 1),
    ("card", "card by its own clock ms", 2),
    ("idle", "card idle ms", 2),
    ("pipe", "pipelines waited ms", 2),
    ("draws", "draws a frame", 0),
)


def mean(values):
    return statistics.fmean(values) if values else float("nan")


def main():
    log, first, last = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    phases, rows = [], []
    for raw in open(log, encoding="utf-8", errors="replace"):
        line = ANSI.sub("", raw.rstrip("\n"))
        m = TS.match(line)
        if not m:
            continue
        t = datetime.fromisoformat(m.group(1)[:26])
        p = PHASE.search(line)
        if p:
            phases.append((int(p.group(1)), int(p.group(2)), int(p.group(4)), float(p.group(5)), float(p.group(6)), float(p.group(7)), int(p.group(8)), t))
        rows.append((t, line))
    stats = {}
    for i, p in enumerate(phases):
        if not first <= p[0] <= last:
            continue
        start = phases[i - 1][7] if i else None
        lead = timedelta(seconds=5 if start is None or (p[7] - start).total_seconds() >= 18 else 3)
        lines = [line for t, line in rows if (start is None or t >= start + lead) and t <= p[7]]

        def got(rx):
            return [m for m in (rx.search(line) for line in lines) if m]

        rec, thin, at, us, cpu, card, pipe = got(RECORD), got(THIN), got(LINE), got(USUAL), got(CPU), got(CARD), got(PIPE)
        stood, passes, wide = got(STOOD), got(PASS), got(WIDE)
        each = [[int(x) for x in m.group(1).split()] for m in got(EACH)]
        steps = [abs(b - a) for s in each for a, b in zip(s, s[1:])]
        frames = [x for s in each for x in s]
        stats[p[0]] = {
            "bits": p[1], "frames": p[2], "mean": p[3], "median": p[4], "p90": p[5], "draws": p[6],
            "usual": mean([float(m.group(1)) for m in us]),
            "present": mean([float(m.group(3)) for m in at]),
            "work": mean([float(m.group(1)) for m in at]),
            "stood": mean([float(m.group(2)) for m in stood]),
            "step": mean(steps),
            "short": 100 * sum(x < 36 for x in frames) / len(frames) if frames else float("nan"),
            "close": mean([float(m.group(4)) for m in passes]),
            "pass": mean([float(m.group(1)) + float(m.group(2)) for m in passes]),
            "slots": mean([float(m.group(7)) for m in wide]),
            "aheadms": mean([float(m.group(4)) for m in wide]),
            "aheadslots": mean([float(m.group(2)) for m in wide]),
            "again": mean([float(m.group(3)) for m in wide]),
            "calls": mean([float(m.group(1)) for m in rec]),
            "thin": mean([float(m.group(2)) for m in thin]),
            "percall": mean([float(m.group(2)) * 1000.0 / float(m.group(1)) for m in thin if float(m.group(1)) > 0]),
            "cpu": mean([float(m.group(1)) + float(m.group(2)) for m in cpu]),
            "card": mean([float(m.group(3)) for m in card]),
            "idle": mean([float(m.group(1)) for m in card]),
            "pipe": mean([float(m.group(3)) for m in pipe]),
        }
    print(f"log: {log}, phases {first}..{last}")
    two = any(s["bits"] > 1 for s in stats.values())
    side = (sys.argv[4].split(",") + ["", "", ""])[:3] if len(sys.argv) > 4 else ["off", "A", "B"]
    names = {0: side[0], 1: side[1], 2: side[0], 3: side[2]}
    print("phase mode    " + " ".join(f"{name[:24]:>24}" for _, name, _ in KEYS))
    for n in sorted(stats):
        s = stats[n]
        print(f"{n:5} {names.get(s['bits'], '?'):8}" + " ".join(f"{s[key]:24.{d}f}" for key, _, d in KEYS))

    def off(n):
        return n in stats and stats[n]["bits"] in (0, 2)

    def report(title, chosen, steps):
        pairs = [(n, [n - steps, n + steps]) for n in sorted(stats) if chosen(n) and off(n - steps) and off(n + steps)]
        print(f"\n{title}: {len(pairs)} pairs (the phase against the mean of the {side[0]} phases {steps} before and {steps} after)")
        for key, name, d in KEYS:
            diffs, bases = [], []
            for n, near in pairs:
                base = mean([stats[k][key] for k in near])
                if base != base and key in ("slots", "aheadms", "aheadslots", "again"):
                    base = 0.0  # (no such line in the off phases)
                if stats[n][key] == stats[n][key] and base == base:
                    diffs.append(stats[n][key] - base)
                    bases.append(base)
            if not diffs:
                continue
            med, base = statistics.median(diffs), mean(bases)
            pct = f"{med / base * 100:+6.1f} %" if base else "        "
            se = statistics.pstdev(diffs) * 1.2533 / max(len(diffs) ** 0.5, 1.0)
            print(
                f"  {name:<40} {side[0]} {base:9.{d}f}   median diff {med:+9.{d + 1}f} {pct}   lower in "
                f"{sum(1 for x in diffs if x < 0):2}/{len(diffs)}   sd {statistics.pstdev(diffs):8.{d + 1}f}   error of the median ~{se:.{d + 1}f}   mean {mean(diffs):+8.{d + 1}f}"
            )

    report(side[1], lambda n: stats[n]["bits"] == 1, 1)
    if two:
        report(side[2], lambda n: stats[n]["bits"] == 3, 1)
    report(f"CONTROL, {side[0]} against {side[0]}", off, 2)


main()
