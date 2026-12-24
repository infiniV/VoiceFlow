"""Empty and near-empty output rates from `vf-bench probe` files, and what each retry recovers.

    python bench/stt/probe.py <probe.jsonl> ...
"""
import json, sys
from collections import defaultdict
from math import sqrt
from pathlib import Path


def wilson(k, n):
    if not n:
        return 0, 0
    p, z = k / n, 1.96
    c, h = p + z * z / (2 * n), z * sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return 100 * (c - h) / (1 + z * z / n), 100 * (c + h) / (1 + z * z / n)


for path in sys.argv[1:]:
    by = defaultdict(list)
    for r in map(json.loads, open(path)):
        by[r["set"]].append(r)
        by["all"].append(r)
    print(f"## {Path(path).stem}")
    for s, rs in by.items():
        empty, lost = [r for r in rs if not r["words"]], [r for r in rs if r["sparse"] and r["words"]]
        a, b = wilson(len(empty), len(rs))
        rec = {k: f"{sum(1 for r in empty if len(r['retries'][k].split()) >= 0.6 * r['speech_ms'] / 1000)}/{len(empty)}" for k in (empty[0]["retries"] if empty else [])}
        recs = {k: f"{sum(1 for r in lost if len(r['retries'][k].split()) >= 0.6 * r['speech_ms'] / 1000)}/{len(lost)}" for k in (lost[0]["retries"] if lost else [])}
        print(f"   {s:15} windows {len(rs):5} empty {len(empty):3} = {100*len(empty)/len(rs):.2f}% [{a:.2f}-{b:.2f}]  near-empty {len(lost):3}  errors {sum(1 for r in rs if r['error'])}")
        if s == "all":
            print("      empties recovered by", rec, "\n      near-empties recovered by", recs)
            print("      empty lengths s:", sorted(round(r["audio_ms"] / 1000, 1) for r in empty))
