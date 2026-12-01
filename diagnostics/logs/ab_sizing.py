# Author: libs (hle-d3d12-amd)
"""A `HLE_AB` run with one switch (bit 0) and `HLE_SIZING=light` (diagnostics build): per phase the frames, the
long frames, the sweeps, the list scratch chunks made and freed, the submitting thread's work, the recording threads'
list calls and the PC's free RAM; then each phase with the switch on against the mean of its nearest phases with it off,
before and after (frames drift during a run). Lines count in a phase from 5 s after its start. Read only.

Usage: python -I ab_sizing.py <log> <first phase> <last phase>"""
import re
import statistics
import sys
from datetime import datetime, timedelta

sys.stdout.reconfigure(encoding="utf-8")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PHASE = re.compile(r"A/B phase (\d+) bits (\d+) on \[[^\]]*\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws")
N = r"([\d.]+)"
SCRATCH = re.compile(
    rf"sizing: list scratch per frame: {N} chunks made \({N} MB\), {N} freed by the sweep's trim \({N} MB\), {N} freed over the cap "
    rf"\({N} MB\); kept now (\d+) \({N} MB\); sweeps {N} a frame, {N} ms a frame, the longest {N} ms"
)
USUAL = re.compile(rf"usual frame \(the mean of (\d+) not long\): {N} ms .*?submit thread: at work {N} ms .*?; (\d+) submissions, preparing {N}")
LONG = re.compile(r"hle_gpu::framelog: long frame ")
RECORDING = re.compile(rf"recording per frame \((\d+) frames\): (\d+) list calls {N} ms")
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
        phases.append((int(p.group(1)), int(p.group(2)), int(p.group(3)), float(p.group(4)), float(p.group(5)), float(p.group(6)), t))
    rows.append((t, line))

by_number = {p[0]: p for p in phases}
stats = {}
for i, p in enumerate(phases):
    if not first <= p[0] <= last:
        continue
    start = phases[i - 1][6] if i > 0 else None
    end = p[6]
    lines = [line for t, line in rows if (start is None or t >= start + LEAD) and t <= end]
    s = {"bit": p[1] & 1, "frames": p[2], "mean": p[3], "median": p[4], "p90": p[5]}

    def mean_of(rx, group):
        values = [float(m.group(group)) for m in (rx.search(line) for line in lines) if m]
        return statistics.fmean(values) if values else float("nan")

    s["sweep_ms"] = mean_of(SCRATCH, 10)
    s["sweep_long"] = max([float(m.group(11)) for m in (SCRATCH.search(line) for line in lines) if m] or [float("nan")])
    s["made"] = mean_of(SCRATCH, 1)
    s["trimmed_mb"] = mean_of(SCRATCH, 4)
    s["kept_mb"] = mean_of(SCRATCH, 8)
    s["submit"] = mean_of(USUAL, 3)
    s["recording"] = mean_of(RECORDING, 3)
    s["free_mb"] = mean_of(FREE, 1)
    s["long"] = sum(1 for line in lines if LONG.search(line))
    stats[p[0]] = s

cols = [
    ("mean", "frame mean", "{:7.1f}"),
    ("median", "median", "{:7.1f}"),
    ("p90", "p90", "{:7.1f}"),
    ("long", "long frames", "{:5.0f}"),
    ("submit", "submit work ms", "{:6.1f}"),
    ("sweep_ms", "sweep ms/frame", "{:6.2f}"),
    ("sweep_long", "longest sweep", "{:6.1f}"),
    ("made", "chunks made/frame", "{:6.2f}"),
    ("trimmed_mb", "trimmed MB/frame", "{:6.2f}"),
    ("kept_mb", "kept MB", "{:5.0f}"),
    ("recording", "recording ms", "{:6.1f}"),
    ("free_mb", "free RAM MB", "{:6.0f}"),
]
print(f"log: {log}, phases {first}..{last}")
print("phase bit frames " + " ".join(f"{name:>10}" for _, name, _ in cols))
for n in sorted(stats):
    s = stats[n]
    print(f"{n:5} {s['bit']:3} {s['frames']:6} " + " ".join(f"{fmt.format(s[key]):>10}" for key, _, fmt in cols))

print("\neach phase with the switch on against the mean of its nearest off phases (before and after):")
deltas = {key: [] for key, _, _ in cols}
better = {key: 0 for key in ("mean", "median", "p90", "submit", "long")}
pairs = 0
ons = [n for n in sorted(stats) if stats[n]["bit"] == 1]
for n in ons:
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
        deltas[key].append(d)
        if key in better and d < 0:
            better[key] += 1
        pct = f" ({d / off * 100:+.1f}%)" if key in ("mean", "median", "p90", "submit", "sweep_ms", "made", "recording") and off else ""
        parts.append(f"{name} {d:+.2f}{pct}")
    print(f"  phase {n} vs {[k for k in (before, after) if k is not None]}: " + "; ".join(parts))

if pairs:
    print(f"\n{pairs} pairs; on lower than its off neighbours in: " + ", ".join(f"{k} {v}/{pairs}" for k, v in better.items()))
    print("median of the differences (on - off): " + "; ".join(f"{name} {statistics.median(deltas[key]):+.2f}" for key, name, _ in cols if deltas[key]))
