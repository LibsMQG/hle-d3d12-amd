"""Lists the reads of a ray query's committed hit that a program makes without testing that there is one.

    python -I tools/ray-query-guards.py target/shader-replace
    python -I tools/ray-query-guards.py "target/shader-replace/**/3592426e*.dxil"

Takes compiled programs (`.dxil`), or folders of them with their subfolders, disassembles each with dxc
(`DXC`, else the newest Windows Kit's) and follows its control flow: a read of a committed hit's
instance, geometry, primitive, face, barycentrics or transforms is behind the test when every way to it
passes a branch that holds only if that query's CommittedStatus() is COMMITTED_TRIANGLE_HIT. The
sources do not tell: a `select` on the hit after the reads looks like a test, and the reads are made
all the same.

D3D12 leaves those values undefined on a miss. A driver may read them from the card's memory all the
same: AMD's compiled programs read the structure's first instance, at address 0x40 when the structure
is empty, and the card is lost (`shaders/replace/README.md`, "Ray tracing").

Exits with 1 if a program makes such a read, with 2 if one could not be read.
"""
import collections
import concurrent.futures
import glob
import os
import pathlib
import re
import subprocess
import sys

# DXIL operations: the committed hit's status, and the values D3D12 defines only on a triangle hit.
STATUS = 184
VALUES = {
    188: "object to world", 189: "world to object", 192: "front face", 194: "barycentrics",
    207: "instance index", 208: "instance ID", 209: "geometry index", 210: "primitive index",
    211: "object ray origin", 212: "object ray direction", 215: "instance contribution",
}
HIT = "1"  # COMMITTED_TRIANGLE_HIT


def compiler():
    named = os.environ.get("DXC")
    if named:
        return named
    kits = sorted(glob.glob(r"C:\Program Files (x86)\Windows Kits\10\bin\*\x64\dxc.exe"))
    return kits[-1] if kits else "dxc"


class Function:
    """One function of a disassembly: its blocks, the values they define and where each branch goes."""

    def __init__(self, body):
        self.blocks = collections.OrderedDict(entry=[])
        at = "entry"
        for line in body.split("\n"):
            label = re.match(r"; <label>:(\S+)", line) or re.match(r"([\w.$-]+):", line)
            if label:
                at = "%" + label.group(1).rstrip(":")
                self.blocks[at] = []
            elif line.strip():
                self.blocks[at].append(line.strip())
        self.defs = {}
        for lines in self.blocks.values():
            for line in lines:
                made = re.match(r"(%[\w.]+) = (.*)$", line)
                if made:
                    self.defs[made.group(1)] = made.group(2)
        self.next = {name: self.ways("\n".join(lines)) for name, lines in self.blocks.items()}
        self.without = {}

    @staticmethod
    def ways(text):
        """Where a block goes: (block, what holds on the way there), a condition and its truth."""
        two = re.search(r"^br i1 (\S+), label (\S+), label ([^\s,]+)", text, re.M)
        if two:
            return [(two.group(2), (two.group(1), True)), (two.group(3), (two.group(1), False))]
        one = re.search(r"^br label ([^\s,]+)", text, re.M)
        if one:
            return [(one.group(1), None)]
        many = re.search(r"^switch ", text, re.M)
        return [(x, None) for x in re.findall(r"label ([^\s,\]]+)", text[many.start():])] if many else []

    @staticmethod
    def arms(made):
        return [a for a, _ in re.findall(r"\[ ([^,]+), ([^\]]+) \]", made)]

    def is_status(self, value, query, seen=frozenset()):
        """Whether `value` is the query's committed status, or 0 where it was not asked for."""
        if value in ("0", "undef") or value in seen:
            return True
        made = self.defs.get(value, "")
        asked = re.match(r"call i32 @dx\.op\.rayQuery_StateScalar\.i32\(i32 %d, i32 ([^)]+)\)" % STATUS, made)
        if asked:
            return asked.group(1) == query
        seen = seen | {value}
        if made.startswith("phi "):
            return all(self.is_status(a, query, seen) for a in self.arms(made))
        chosen = re.match(r"select i1 [^,]+, i32 ([^,]+), i32 (\S+)", made)
        return bool(chosen) and all(self.is_status(a, query, seen) for a in chosen.groups())

    def means_hit(self, value, truth, query, seen=frozenset()):
        """Whether `value` being `truth` holds only if the query has a committed triangle hit."""
        if value in ("true", "false"):
            return value != ("true" if truth else "false")
        if (value, truth) in seen:
            return True
        made = self.defs.get(value, "")
        seen = seen | {(value, truth)}
        test = re.match(r"icmp (eq|ne) i32 ([^,]+), (\S+)", made)
        if test:
            how, a, b = test.groups()
            if a in ("0", "undef") or not self.is_status(a, query):
                return False
            return truth == (how == "eq") if b == HIT else b == "0" and truth == (how == "ne")
        both = re.match(r"and i1 ([^,]+), (\S+)", made)
        if both and truth:
            return any(self.means_hit(x, True, query, seen) for x in both.groups())
        either = re.match(r"or i1 ([^,]+), (\S+)", made)
        if either and not truth:
            return any(self.means_hit(x, False, query, seen) for x in either.groups())
        turned = re.match(r"xor i1 ([^,]+), true", made)
        if turned:
            return self.means_hit(turned.group(1), not truth, query, seen)
        if made.startswith("phi i1"):
            return all(a == "undef" or self.means_hit(a, truth, query, seen) for a in self.arms(made))
        chosen = re.match(r"select i1 ([^,]+), i1 ([^,]+), i1 (\S+)", made)
        if chosen:
            c, a, b = chosen.groups()
            return ((self.means_hit(a, truth, query, seen) or self.means_hit(c, True, query, seen))
                    and (self.means_hit(b, truth, query, seen) or self.means_hit(c, False, query, seen)))
        return False

    def reached_without(self, query):
        """The blocks some way leads to that passes no test of the query's hit."""
        if query not in self.without:
            seen, todo = {"entry"}, ["entry"]
            while todo:
                for name, held in self.next[todo.pop()]:
                    if name in seen or name not in self.blocks:
                        continue
                    if held is None or not self.means_hit(held[0], held[1], query):
                        seen.add(name)
                        todo.append(name)
            self.without[query] = seen
        return self.without[query]

    def reads(self):
        """Each read of a committed hit's value: (what, whether it is behind the test)."""
        for name, lines in self.blocks.items():
            for line in lines:
                read = re.search(r"@dx\.op\.rayQuery_\w+(?:\.\w+)?\(i32 (\d+), i32 ([^,)]+)", line)
                if read and int(read.group(1)) in VALUES:
                    yield VALUES[int(read.group(1))], name not in self.reached_without(read.group(2))


def check(path):
    """(path, ray queries traced, reads, the ones without the test by what they read), or None."""
    run = subprocess.run([compiler(), "-dumpbin", path], capture_output=True)
    text = run.stdout.decode("utf-8", "replace").replace("\r\n", "\n")
    if run.returncode or "\ndefine " not in text:
        return path, None, 0, {}
    traced, reads, bare = 0, 0, collections.Counter()
    for body in re.findall(r"^define [^\n]*\{\n(.*?)^\}", text, re.S | re.M):
        traced += len(re.findall(r"@dx\.op\.rayQuery_TraceRayInline\(", body))
        for what, tested in Function(body).reads():
            reads += 1
            bare[what] += not tested
    return path, traced, reads, {k: n for k, n in bare.items() if n}


def programs(asked):
    for a in asked:
        found = pathlib.Path(a).rglob("*.dxil") if os.path.isdir(a) else glob.glob(a, recursive=True)
        yield from sorted(str(p) for p in found)


def main():
    paths = list(programs(sys.argv[1:]))
    if not paths:
        sys.exit(__doc__)
    sys.setrecursionlimit(100_000)
    with concurrent.futures.ProcessPoolExecutor(min(8, os.cpu_count() or 1)) as pool:
        found = list(pool.map(check, paths, chunksize=4))
    unread = [path for path, traced, _, _ in found if traced is None]
    for path in unread:
        print(f"{path}: not read (dxc did not disassemble it)")
    rays = [f for f in found if f[1]]
    for path, traced, reads, bare in rays:
        if bare:
            what = ", ".join(f"{n} {k}" for k, n in sorted(bare.items()))
            print(f"{path}: {sum(bare.values())} of {reads} reads without the test ({what}), {traced} rays traced")
    bad = sum(1 for f in rays if f[3])
    print(f"{len(paths)} programs, {len(rays)} with ray queries, {bad} read a hit without testing that there is one")
    sys.exit(1 if bad else 2 if unread else 0)


if __name__ == "__main__":
    main()
