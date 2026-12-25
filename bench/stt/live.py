#!/usr/bin/env python3
"""The live words of the pill, scored: vf-bench run with and without `--live 1` over the same clips.

    bench/stt/live.py <run without> <run with>

For each set: clips whose final text is not the same byte for byte (must be 0), clips that showed words, seconds from the
start of the clip to the first word, the longest wait for a next word while the voice went on, words shown that differ from
the final text (word error rate against it, up to the last word shown), words shown twice in a row that the final text has
once, and the share of the time spent looking.
"""
import json
import re
import statistics
import sys
from collections import defaultdict


def rows(path):
    return {r["id"]: r for r in map(json.loads, open(path))}


def words(text):
    return re.findall(r"[^\W_]+(?:'[^\W_]+)*", text.lower())


def against(shown, final):
    """Word errors of `shown` against the beginning of `final` that fits it best."""
    row = list(range(len(shown) + 1))
    best = row[-1]
    for i, w in enumerate(final, 1):
        above, row = row, [i]
        for j, s in enumerate(shown, 1):
            row.append(min(above[j - 1] + (s != w), above[j] + 1, row[j - 1] + 1))
        best = min(best, row[-1])
    return best


def twice(ws):
    return sum(ws[i : i + n] == ws[i + n : i + 2 * n] for n in (1, 2, 3) for i in range(len(ws) - 2 * n + 1))


def main():
    plain, live = map(rows, sys.argv[1:3])
    sets = defaultdict(list)
    for r in live.values():
        sets[r["set"]].append(r)
    print("| Set | Clips | Final text differs | Showed words | First word, s: p50 | p95 | Longest wait, s: p50 | p95 | Words wrong, % | Words left out at the end, p50 | Said twice | Time looking, % | Look, ms: p50 | max |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    for name, rs in sets.items():
        differs = sum(r["text"] != plain[r["id"]]["text"] for r in rs)
        saw = [r for r in rs if r.get("shown")]
        first, wait, wrong, total, dup, late = [], [], 0, 0, 0, []
        for r in saw:
            at = [t for t, _ in r["shown"]]
            first.append(at[0] / 1000)
            wait.append(max((b - a for a, b in zip(at, at[1:])), default=0) / 1000)
            said, final = words("".join(w for _, w in r["shown"])), words(r["text"])
            wrong += against(said, final)
            total += len(said)
            dup += max(0, twice(said) - twice(final))
            late.append(len(final) - len(said))
        looks = [ms for r in rs for ms in r.get("looks_ms", [])]
        q = lambda xs, p: f"{sorted(xs)[min(len(xs) - 1, int(p * len(xs)))]:.1f}" if xs else ""
        share = 100 * sum(looks) / sum(r["audio_ms"] for r in rs)
        print(f"| {name} | {len(rs)} | {differs} | {len(saw)} | {q(first, .5)} | {q(first, .95)} | {q(wait, .5)} | {q(wait, .95)} | {100 * wrong / max(1, total):.1f} | {q(late, .5)} | {dup} | {share:.1f} | {statistics.median(looks) if looks else 0:.0f} | {max(looks, default=0)} |")


main()
