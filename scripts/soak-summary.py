"""Summarize observer, private desktop and installed Studio CSVs.

python -X utf8 scripts/soak-summary.py target/soak-live.csv target/soak-studio/long.csv
For each signal the five medians in order include process warm-up. GUI object
counts are snapshots. Changes in working set alone do not establish a leak.
"""
import argparse
from collections import defaultdict
import csv
from pathlib import Path
from statistics import median


def describe(rows, key, divisor=1):
    values = [float(r[key])/divisor for r in rows]
    count = len(values)
    n = min(5, count)
    blocks = [median(values[i*count//n:(i+1)*count//n]) for i in range(n)]
    suffix = "_MiB" if divisor > 1 else ""
    print(f"    {key}{suffix} min={min(values):.2f} median={median(values):.2f} max={max(values):.2f} "
          f"block_medians={' '.join(f'{v:.2f}' for v in blocks)}")


def summarize(path):
    print(path)
    with path.open(encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        fields = reader.fieldnames or []
        observer = "Ping" in fields
        installed = "Phase" in fields
        live = observer or installed
        groups = defaultdict(list)
        for row in reader:
            if observer:
                key = (row["Name"], row["Process"], row["Start"])
            elif installed:
                key = (row["Phase"],)
            else:
                key = (row["phase"],)
            groups[key].append(row)
    if not groups:
        raise ValueError(f"Empty log {path}")
    if not observer:
        cycle = "Cycle" if installed else "cycle"
        opens = [int(r[cycle]) for r in groups["open",]]
        closes = [int(r[cycle]) for r in groups["closed",]]
        if not opens or opens != closes or opens != list(range(1, len(opens)+1)) or not groups["settled",]:
            raise ValueError("Incomplete Studio run")
        if installed:
            identities = {(r["Process"], r["SHA256"]) for block in groups.values() for r in block}
            if len(identities) != 1:
                raise ValueError("Installed Studio process changed")
            pid, digest = identities.pop()
            print(f"  cycles={len(opens)} pid={pid} sha256={digest}")
    if not live:
        if len(groups["settled",]) != 1:
            raise ValueError("Expected one settled sample from the isolated probe")
        final = groups["settled",][0]
        print(f'  cycles={final["cycle"]} scroll_checks={final["scroll_checks"]} errors={final["scroll_errors"]}')
        if int(final["scroll_errors"]):
            raise ValueError("DPI changed the logical scroll position")
    for key, rows in groups.items():
        time, cpu, scale = ("Seconds", "CpuMs", 1) if live else ("elapsed_ms", "cpu_us", 1000)
        elapsed = (float(rows[-1][time])-float(rows[0][time]))/scale
        delta_ms = (float(rows[-1][cpu])-float(rows[0][cpu]))/scale
        print(f"  {' '.join(key)} n={len(rows)} span_s={elapsed:.2f} cpu_ms={delta_ms:.2f}")
        if observer and key[0] == "NativeBar":
            failures = sum(r["Ping"] != "1" for r in rows)
            gaps = [float(b[time])-float(a[time]) for a, b in zip(rows, rows[1:])]
            print(f"    missed_WM_NULL={failures} max_gap_s={max(gaps, default=0):.2f}")
        for field in (["Private", "WorkingSet", "Handles", "Threads", "User", "Gdi"] if live
                      else ["private", "ws", "handles", "user", "gdi"]):
            describe(rows, field, 1024**2 if field.lower() in {"private", "workingset", "ws"} else 1)
        for field in ("rust_bytes", "rust_blocks", "heap_allocated", "heap_committed"):
            if field in fields:
                describe(rows, field)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path, nargs="+")
    for filename in parser.parse_args().csv:
        summarize(filename)
