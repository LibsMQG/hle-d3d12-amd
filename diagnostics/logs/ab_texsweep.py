# Author: libs (hle-d3d12-amd)
"""A `HLE_AB` run with one switch (bit 0) and `HLE_SIZING=light` (diagnostics build): per phase the frames, the
long frames, the submitting thread's work, and the sweep's look over the title's textures (`HLE_SWEEP_CHUNKED`:
looks, those the room rule asked for, textures looked at, candidates, copies let go, the time under the table's lock and
in all, the longest look), with the card's use, the copies made again and the PC's free RAM beside them; then each phase
with the switch on against the mean of its nearest phases with it off, before and after (the scene drifts during a run).
Lines count in a phase from 5 s after its start. Read only.

Usage: python -I ab_texsweep.py <log> <first phase> <last phase>"""
import re
import statistics
import sys
from datetime import datetime, timedelta

sys.stdout.reconfigure(encoding="utf-8")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PHASE = re.compile(
    r"A/B phase (\d+) bits (\d+) on \[[^\]]*\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws"
)
N = r"([\d.]+)"
LOOK = re.compile(
    rf"sizing: the sweep's look over the title's textures: {N} looks \({N} the room rule asked for, {N} a wait skipped, "
    rf"{N} stopped at the cap\); a look: {N} textures looked at \({N} with no host copy\), {N} held, {N} let go "
    rf"\({N} MB\), {N} ms under the table's lock, {N} ms in all; {N} ms a frame, the longest look {N} ms"
)
USUAL = re.compile(rf"usual frame \(the mean of (\d+) not long\): {N} ms .*?submit thread: at work {N} ms")
LONG = re.compile(r"hle_gpu::framelog: long frame ")
CARD = re.compile(r"memory housekeeping: card (\d+) MB in use")
AGAIN = re.compile(r"made again \d+ MB \((\d+) MB in the last 5 s\)")
ROOM = re.compile(r"room rule let go \d+ \((\d+) MB\) in (\d+) sweeps")
FREE = re.compile(r"memory housekeeping: .*?free RAM (\d+) MB")
LEAD = timedelta(seconds=5)

log, first, last = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
phases = []  # number, bits, frames, mean, median, p90, end
rows = []
for raw in open(log, encoding="utf-8", errors="replace"):
    line = ANSI.sub("", raw.rstrip("\n"))
    m = TS.match(line)
    if not m:
        continue
    t = datetime.fromisoformat(m.group(1)[:26])
    p = PHASE.search(line)
    if p:
        phases.append(
            (int(p.group(1)), int(p.group(2)), int(p.group(3)), float(p.group(4)), float(p.group(5)), float(p.group(6)), t)
        )
    rows.append((t, line))

stats = {}
for i, p in enumerate(phases):
    if not first <= p[0] <= last:
        continue
    start = phases[i - 1][6] if i > 0 else None
    end = p[6]
    lines = [line for t, line in rows if (start is None or t >= start + LEAD) and t < end]
    s = {"bit": p[1] & 1, "frames": p[2], "mean": p[3], "median": p[4], "p90": p[5]}

    def values(rx, group):
        return [float(m.group(group)) for m in (rx.search(line) for line in lines) if m]

    def mean_of(rx, group):
        v = values(rx, group)
        return statistics.fmean(v) if v else float("nan")

    def total_of(rx, group):
        v = values(rx, group)
        return sum(v) if v else float("nan")

    def span_of(rx, group):
        v = values(rx, group)
        return v[-1] - v[0] if len(v) > 1 else float("nan")

    def most_of(rx, group):
        v = values(rx, group)
        return max(v) if v else float("nan")

    s["looks"] = total_of(LOOK, 1)
    s["room_looks"] = total_of(LOOK, 2)
    s["waited"] = total_of(LOOK, 3)
    s["capped"] = total_of(LOOK, 4)
    s["seen"] = mean_of(LOOK, 5)
    s["no_copy"] = mean_of(LOOK, 6)
    s["held"] = mean_of(LOOK, 7)
    s["let_go"] = mean_of(LOOK, 8)
    s["let_go_mb"] = mean_of(LOOK, 9)
    s["lock_ms"] = mean_of(LOOK, 10)
    s["look_ms"] = mean_of(LOOK, 11)
    s["look_frame_ms"] = mean_of(LOOK, 12)
    s["longest"] = most_of(LOOK, 13)
    s["submit"] = mean_of(USUAL, 3)
    s["long"] = sum(1 for line in lines if LONG.search(line))
    s["card_mb"] = mean_of(CARD, 1)
    s["card_end"] = values(CARD, 1)[-1] if values(CARD, 1) else float("nan")
    s["again_mb"] = mean_of(AGAIN, 1)
    s["room_mb"] = span_of(ROOM, 1)
    s["free_mb"] = mean_of(FREE, 1)
    stats[p[0]] = s

cols = [
    ("mean", "frame mean", "{:7.1f}"),
    ("median", "median", "{:7.1f}"),
    ("p90", "p90", "{:7.1f}"),
    ("long", "long frames", "{:5.0f}"),
    ("submit", "submit work ms", "{:6.1f}"),
    ("looks", "looks", "{:5.0f}"),
    ("room_looks", "room looks", "{:5.0f}"),
    ("seen", "seen a look", "{:7.0f}"),
    ("no_copy", "no copy a look", "{:7.0f}"),
    ("held", "held a look", "{:6.0f}"),
    ("let_go", "let go a look", "{:6.1f}"),
    ("let_go_mb", "MB a look", "{:6.1f}"),
    ("lock_ms", "lock ms a look", "{:6.2f}"),
    ("look_ms", "ms a look", "{:6.2f}"),
    ("look_frame_ms", "look ms/frame", "{:6.2f}"),
    ("longest", "longest look", "{:6.1f}"),
    ("waited", "waits", "{:5.0f}"),
    ("capped", "at the cap", "{:5.0f}"),
    ("card_mb", "card MB", "{:6.0f}"),
    ("card_end", "card MB at end", "{:6.0f}"),
    ("room_mb", "room MB let go", "{:6.0f}"),
    ("again_mb", "made again MB", "{:6.1f}"),
    ("free_mb", "free RAM MB", "{:6.0f}"),
]
# Lower is better in these; the rest are there to be read, not judged.
BETTER = ("mean", "median", "p90", "long", "submit", "look_ms", "lock_ms", "look_frame_ms", "longest")
PERCENT = ("mean", "median", "p90", "submit", "look_ms", "look_frame_ms", "longest")

print(f"log: {log}, phases {first}..{last}")
print("phase bit frames " + " ".join(f"{name:>14}" for _, name, _ in cols))
for n in sorted(stats):
    s = stats[n]
    print(f"{n:5} {s['bit']:3} {s['frames']:6} " + " ".join(f"{fmt.format(s[key]):>14}" for key, _, fmt in cols))

print("\neach phase with the switch on against the mean of its nearest off phases (before and after):")
deltas = {key: [] for key, _, _ in cols}
better = {key: 0 for key in BETTER}
pairs = 0
for n in [n for n in sorted(stats) if stats[n]["bit"] == 1]:
    before = next((k for k in range(n - 1, first - 1, -1) if k in stats and stats[k]["bit"] == 0), None)
    after = next((k for k in range(n + 1, last + 1) if k in stats and stats[k]["bit"] == 0), None)
    near = [stats[k] for k in (before, after) if k is not None]
    if not near:
        continue
    pairs += 1
    parts = []
    for key, name, _ in cols:
        off = statistics.fmean(x[key] for x in near)
        d = stats[n][key] - off
        if d == d:  # not NaN
            deltas[key].append(d)
            if key in better and d < 0:
                better[key] += 1
        pct = f" ({d / off * 100:+.1f}%)" if key in PERCENT and off else ""
        parts.append(f"{name} {d:+.2f}{pct}")
    print(f"  phase {n} vs {[k for k in (before, after) if k is not None]}: " + "; ".join(parts))

if pairs:
    print(f"\n{pairs} pairs; on lower than its off neighbours in: " + ", ".join(f"{k} {v}/{pairs}" for k, v in better.items()))
    print(
        "median of the differences (on - off): "
        + "; ".join(f"{name} {statistics.median(deltas[key]):+.2f}" for key, name, _ in cols if deltas[key])
    )

on_longest = [stats[n]["longest"] for n in stats if stats[n]["bit"] == 1 and stats[n]["longest"] == stats[n]["longest"]]
off_longest = [stats[n]["longest"] for n in stats if stats[n]["bit"] == 0 and stats[n]["longest"] == stats[n]["longest"]]
if on_longest and off_longest:
    print(
        f"\nthe longest look of a phase: on {sorted(on_longest)[-5:]} ms (median {statistics.median(on_longest):.1f}), "
        f"off {sorted(off_longest)[-5:]} ms (median {statistics.median(off_longest):.1f})"
    )
