"""Summarize same-host observer logs for a single writer run."""
from pathlib import Path
import sys

writer, prefix = sys.argv[1:]


def rows(name):
    for line in Path(name).read_text().splitlines():
        micros, *row = line.split()
        yield int(micros), row


operations = [(time, row[1]) for time, row in rows(writer) if row[0] == "begin"]
ends = {row[1]: time for time, row in rows(writer) if row[0] == "end"}
events = list(rows(prefix + ".notify"))
native = list(rows(prefix + ".native"))
for i, (start, name) in enumerate(operations):
    limit = operations[i + 1][0] if i + 1 < len(operations) else float("inf")
    trace = [(t, r) for t, r in events if start <= t < limit]
    raw = [(t, r) for t, r in native if start <= t < limit]
    mapped = [(t, r) for t, r in trace if r[0] == "notify"]
    print(name, "native/notify", len(raw), len(mapped))
    print("  raw", *[row[2] for _, row in raw])
    for key, data in (("native", raw), ("notify", mapped)):
        real = [(t, r) for t, r in data if not r[1].startswith("._")]
        if real:
            print("  first", key, round((real[0][0] - start) / 1000, 1))
    for mode in ("quiet", "hint"):
        stats = [(t, row) for t, row in trace if row[0] == mode and not row[1].startswith("._")]
        print(" ", mode, [(row[2], round((t - ends[name]) / 1000, 1)) for t, row in stats])
for mode in ("quiet", "hint"):
    stats = [row for t, row in events if row[0] == mode]
    decodes = [row for row in stats if row[2].startswith(("ready", "incomplete"))]
    print(mode, "stats/decodes/sidecar-decodes", len(stats), len(decodes),
          sum(row[1].startswith("._") for row in decodes))
