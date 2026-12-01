# Author: libs (hle-d3d12-amd)
"""Reads the `HLE_SIZING=1` lines of a diagnostics run (counts only, nothing changed by them): the front refreshes
and the submission's one write-watch asking, one span per copy against sparse spans; the sweep's time per call; the
spare send memory; the physical page numbers given out; the GlobalMemoryStatusEx calls by where they come from.
Beside them the submitting thread's own asking and refresh times from the "preparing per frame" line, for the scale.
Read only.

Usage: python -I sizing.py <log> [first phase] [last phase]
Phases are those of `HLE_AB=<seconds>,<switch>` ("A/B phase N" lines; the switch may be one that does not exist,
only to cut the run in phases): lines logged inside phases first..last count, the rest are left out. Without phases,
every line counts."""
import re
import statistics
import sys
from datetime import datetime

sys.stdout.reconfigure(encoding="utf-8")
ANSI = re.compile(r"\x1b\[[0-9;]*m")
TS = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d+)Z")
PHASE = re.compile(r"A/B phase (\d+) bits (\d+) on \[[^\]]*\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), (\d+) draws")
N = r"([\d.]+)"
FRONT = re.compile(
    rf"sizing: refreshes in front per frame: {N} submissions; one span a copy {N} spans, {N} MB; sparse within 64 KiB {N} spans, "
    rf"{N} MB \({N} %\); the same with at most 8 spans a copy {N} spans, {N} MB \({N} %\); sparse within 2 MiB {N} spans, {N} MB "
    rf"\({N} %\); counted in {N} ms"
)
ASK = re.compile(
    rf"sizing: the submission's asking per frame: {N} submissions; as today \(a span a copy, joined within 8 MiB\) {N} askings, "
    rf"{N} MB; sparse joined within 8 MiB {N} askings, {N} MB \({N} %\); within 2 MiB {N} askings, {N} MB \({N} %\); touching only "
    rf"{N} askings, {N} MB \({N} %\); counted in {N} ms"
)
SWEEPS = re.compile(rf"sizing: sweeps, the last (\d+): mean {N} ms, the longest {N} ms; mean by part \(ms\): (.*?); the longest by part \(ms\): (.*)$")
LONG = re.compile(rf"sizing: a sweep took {N} ms: (.*)$")
SPARES = re.compile(
    rf"sizing: spare send memory: (\d+) buffers kept, {N} MB \(at most {N} MB\); since the last line: the most kept {N} MB, (\d+) "
    rf"spares taken, (\d+) buffers made \({N} MB\), (\d+) dropped over the cap \({N} MB\)"
)
STATUS = re.compile(
    rf"sizing: GlobalMemoryStatusEx per frame: the sweep's {N} calls, {N} ms; the commit sample's {N} calls, {N} ms; others {N} calls, "
    rf"{N} ms; the longest call since the last line: sweep {N} ms, commit sample {N} ms, others {N} ms"
)
PAGES = re.compile(rf"sizing: physical page numbers given out since the start (\d+) \({N} GiB\) of (\d+) \({N} %\), (\d+) pages alive \({N} GiB\)")
PREP = re.compile(
    rf"preparing per frame, the submitting thread: {N} ms asking the write watch \({N} of them finding what to ask\), {N} putting "
    rf"the title's bytes under flights' writes, {N} in the lists' steps \(refreshes {N} in {N} flushes of {N}, {N} of them known to copy nothing"
)
ALL = re.compile(rf"asking about title memory per frame, all threads: {N} kernel askings over {N} MB \({N} ms")
FRAME = re.compile(r"hle_gpu::host: [\d.]+ fps, ([\d.]+) ms/frame")

log = sys.argv[1]
first = int(sys.argv[2]) if len(sys.argv) > 2 else None
last = int(sys.argv[3]) if len(sys.argv) > 3 else None
rows = []  # (time, text)
phases = []  # (number, end time, frames, median, p90)
for raw in open(log, encoding="utf-8", errors="replace"):
    line = ANSI.sub("", raw.rstrip("\n"))
    m = TS.match(line)
    if not m:
        continue
    t = datetime.fromisoformat(m.group(1)[:26])
    p = PHASE.search(line)
    if p:
        phases.append((int(p.group(1)), t, int(p.group(3)), float(p.group(5)), float(p.group(6))))
    rows.append((t, line))


def phase_of(t):
    """The phase a line logged at `t` belongs to (its end is the first phase line at or after it)."""
    for number, end, *_ in phases:
        if t <= end:
            return number
    return None


def counted(t):
    if first is None:
        return True
    n = phase_of(t)
    return n is not None and first <= n <= (last if last is not None else n)


def values(rx):
    out = []
    for t, line in rows:
        m = rx.search(line)
        if m and counted(t):
            out.append((t, m))
    return out


def mean(xs):
    return statistics.fmean(xs) if xs else 0.0


print(f"log: {log}")
if first is not None:
    chosen = [p for p in phases if first <= p[0] <= (last if last is not None else p[0])]
    print(f"phases {first}..{last}: {len(chosen)}; frames median per phase: " + ", ".join(f"{p[3]:.1f}" for p in chosen))
    if chosen:
        print(f"  median of phase medians {statistics.median(p[3] for p in chosen):.1f} ms, p90 {statistics.median(p[4] for p in chosen):.1f} ms")
frames = [float(m.group(1)) for _, m in values(FRAME)]
if frames:
    print(f"frame lines: {len(frames)}, median {statistics.median(frames):.1f} ms/frame")

prep = values(PREP)
if prep:
    g = lambda i: mean([float(m.group(i)) for _, m in prep])
    print(
        f"submitting thread (per frame, mean of {len(prep)} lines): asking the write watch {g(1):.2f} ms; refreshes {g(5):.2f} ms in "
        f"{g(6):.0f} flushes of {g(7):.0f} refreshes, {g(8):.0f} known to copy nothing"
    )
asks_all = values(ALL)
if asks_all:
    g = lambda i: mean([float(m.group(i)) for _, m in asks_all])
    print(f"all threads' askings (per frame): {g(1):.0f} askings over {g(2):.0f} MB, {g(3):.2f} ms")

front = values(FRONT)
if front:
    g = lambda i: sum(float(m.group(i)) for _, m in front)
    env = g(3)
    share = lambda mb: mb / env * 100 if env else 0.0
    n = len(front)
    print(f"\nfront refreshes (per frame, mean of {n} lines; shares are of the summed bytes):")
    print(f"  one span a copy        {g(2) / n:8.0f} spans {env / n:9.1f} MB  100 %")
    print(f"  sparse within 64 KiB   {g(4) / n:8.0f} spans {g(5) / n:9.1f} MB  {share(g(5)):5.1f} %")
    print(f"  64 KiB, 8 spans at most{g(7) / n:8.0f} spans {g(8) / n:9.1f} MB  {share(g(8)):5.1f} %")
    print(f"  sparse within 2 MiB    {g(10) / n:8.0f} spans {g(11) / n:9.1f} MB  {share(g(11)):5.1f} %")
    print(f"  counting cost {g(13) / n:.2f} ms a frame; submissions {g(1) / n:.1f} a frame")
    per_line = [float(m.group(6)) for _, m in front]
    print(f"  64 KiB share per line: median {statistics.median(per_line):.0f} %, range {min(per_line):.0f}-{max(per_line):.0f} %")

ask = values(ASK)
if ask:
    g = lambda i: sum(float(m.group(i)) for _, m in ask)
    today = g(3)
    share = lambda mb: mb / today * 100 if today else 0.0
    n = len(ask)
    print(f"\nthe submission's asking (per frame, mean of {n} lines; shares are of the summed bytes):")
    print(f"  as today               {g(2) / n:8.0f} askings {today / n:9.1f} MB  100 %")
    print(f"  sparse, within 8 MiB   {g(4) / n:8.0f} askings {g(5) / n:9.1f} MB  {share(g(5)):5.1f} %")
    print(f"  sparse, within 2 MiB   {g(7) / n:8.0f} askings {g(8) / n:9.1f} MB  {share(g(8)):5.1f} %")
    print(f"  sparse, touching only  {g(10) / n:8.0f} askings {g(11) / n:9.1f} MB  {share(g(11)):5.1f} %")
    print(f"  counting cost {g(13) / n:.2f} ms a frame")

status = values(STATUS)
if status:
    g = lambda i: mean([float(m.group(i)) for _, m in status])
    top = lambda i: max(float(m.group(i)) for _, m in status)
    print(f"\nGlobalMemoryStatusEx (per frame, mean of {len(status)} lines; the longest of any line):")
    print(f"  the sweep's        {g(1):6.2f} calls {g(2):7.2f} ms   longest {top(7):6.1f} ms")
    print(f"  the commit sample  {g(3):6.2f} calls {g(4):7.2f} ms   longest {top(8):6.1f} ms")
    print(f"  others             {g(5):6.2f} calls {g(6):7.2f} ms   longest {top(9):6.1f} ms")

sweeps = values(SWEEPS)
if sweeps:
    print(f"\nsweeps ({len(sweeps)} lines of their last calls):")
    for t, m in sweeps:
        print(f"  {t:%H:%M:%S} {m.group(1)} calls: mean {m.group(2)} ms, longest {m.group(3)} ms; longest by part: {m.group(5)}")
    print(f"  mean over the lines {mean([float(m.group(2)) for _, m in sweeps]):.2f} ms, longest {max(float(m.group(3)) for _, m in sweeps):.2f} ms")
long = values(LONG)
if long:
    print(f"  sweeps of 4 ms or more: {len(long)}; the longest:")
    for t, m in sorted(long, key=lambda x: -float(x[1].group(1)))[:5]:
        print(f"    {t:%H:%M:%S} {m.group(1)} ms: {m.group(2)}")

spares = values(SPARES)
if spares:
    print("\nspare send memory:")
    print(f"  the most kept {max(float(m.group(4)) for _, m in spares):.0f} MB (at most {spares[-1][1].group(3)} MB); kept at the last line {spares[-1][1].group(2)} MB")
    print(
        f"  over the lines: {sum(int(m.group(5)) for _, m in spares)} spares taken, {sum(int(m.group(6)) for _, m in spares)} buffers made "
        f"({sum(float(m.group(7)) for _, m in spares):.0f} MB), {sum(int(m.group(8)) for _, m in spares)} dropped over the cap"
    )

pages = values(PAGES) if first is None else [(t, PAGES.search(line)) for t, line in rows if PAGES.search(line)]
if pages:
    print("\nphysical page numbers (every line of the run):")
    for t, m in pages:
        print(f"  {t:%H:%M:%S} given out {m.group(1)} ({m.group(2)} GiB, {m.group(4)} % of the limit), alive {m.group(5)} ({m.group(6)} GiB)")
