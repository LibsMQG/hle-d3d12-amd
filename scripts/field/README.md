# Field kit

Every number in [docs/tuning.md](../../docs/tuning.md) is of one PC: an RX 7900 XTX 24 GB, a
Ryzen 9 5900X and 32 GB of RAM. Most of what the layer sizes by itself — how many helper threads
it starts, how much memory it keeps in place, how big its card buffers are — is sized from the
PC's own numbers by rules that have only ever been checked on that one. These scripts are how
another PC's numbers are taken, on a PC that is not ours, without collecting anything about the
person using it.

PowerShell 5.1, no administrator rights, nothing installed, nothing changed on the PC. There is
**no network code in any of them**: everything they produce is a plain-text file on that PC, and
whoever ran it decides whether to pass it on.

| Script | What it does |
|---|---|
| `consent.ps1` | The question, asked **once** for the whole kit, with the list of what is collected and what never is. Not run on its own: the others include it. The answer is written to `consent-given.txt` and the later steps read it instead of asking again. |
| `census.ps1` | What the PC is made of: card, driver, processor and its caches, memory and its speed, the commit limit, the Windows settings that change how memory and GPU work are scheduled. Starts nothing, needs no build, takes seconds. |
| `verify.ps1` | Checks what has made runs fail elsewhere, writes out the exact command it will run, starts the title through `..\play.ps1 -Tuned`, samples what it costs while you stand still, and writes one summary of the numbers. |

```powershell
powershell -ExecutionPolicy Bypass -File scripts\field\census.ps1
powershell -ExecutionPolicy Bypass -File scripts\field\verify.ps1 -Exe <your copy's exe> -DryRun
powershell -ExecutionPolicy Bypass -File scripts\field\verify.ps1 -Exe <your copy's exe>
```

`verify.ps1` also takes `-Seconds` (how long to measure once frames start, 120 by default),
`-Build release|diag`, `-Repo` if the checkout is not found by itself, `-Out`, and `-FromLog` to
read a log taken earlier instead of starting anything. `-Yes` answers the question in advance,
for whoever has read it.

## What is never collected

No user name, PC name, domain or account; no file paths, not even shortened; no serial number of
anything (card, disk, motherboard, memory modules, SMBIOS/UUID, MachineGuid, monitor); no MAC or
IP address; no list of running or installed programs; no title, game, console or save-game name;
no time zone or language setting; no screenshot, no video, no record of what was pressed; no
memory dump. Every query names the fields it wants one by one — there is no "give me everything"
in these scripts, and they are short enough to read before running.

The summary `verify.ps1` writes is built from a list of lines it looks for, not by removing the
lines it does not want: only the layer's own counter lines, plus the warnings and errors it
raised. The title's own log output is never in it. Anything that still looks like a path is
replaced with `<path>`.

## Two things worth knowing

The log the title writes is long and stays on that PC. It is **not** the file to pass on; the
summary is. A thinned, checked excerpt of a log is made by a separate step when one is needed.

`consent-given.txt` is one person's answer on one PC. It must not travel with the kit: handed
along, it would answer for the next person, who would then never be asked.

## The first thing it checks

Playing commits about 35-40 GB, with bursts above that. On a PC whose commit limit (memory plus
page file) was too low this showed up as crashes (`0x8007000E`), not as slowness, and went away
only when the page file was raised — see [docs/requirements.md](../../docs/requirements.md). Both scripts
report that limit, and `verify.ps1` stops before starting anything if it is under 48 GB, naming
the size to set.

## What is not here yet

The runs that settle one open question at a time — an in-run A/B of the setting that a given PC
can say something about, chosen from what the census found — and the step that makes a redacted
excerpt of a run log. The census and the check come first because they cost the person almost
nothing and say whether the rest is worth doing on that PC.
