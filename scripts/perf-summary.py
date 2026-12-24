#!/usr/bin/env python3
"""Summarise perf-matrix.sh output: pass count, release-to-paste percentiles, tray-ready, RSS, load.

Usage: perf-summary.py <matrix_dir> [--skip-first]   (--skip-first drops run 1 from the latency stats, for Vulkan)
A run is "contended" when the 1-min load before or after it is above 6.
"""
import re
import statistics
import sys
from pathlib import Path


def pct(v, q):
    v = sorted(v)
    if not v:
        return None
    k = (len(v) - 1) * q
    lo, hi = int(k), min(int(k) + 1, len(v) - 1)
    return round(v[lo] + (v[hi] - v[lo]) * (k - lo), 1)


def stats(v):
    if not v:
        return "n=0"
    return f"n={len(v)} p50={pct(v, .5)} p95={pct(v, .95)} min={min(v)} max={max(v)} mean={round(statistics.mean(v), 1)}"


d = Path(sys.argv[1])
skip_first = "--skip-first" in sys.argv
rows = [l.split("\t") for l in (d / "runs.tsv").read_text().splitlines()[1:]]
passed = sum(r[1] == "0" for r in rows)
print(f"{d.name}: {passed}/{len(rows)} runs exit 0")
lat, lat_unc, tray, wall, rss_app, rss_w, comps = [], [], [], [], [], [], []
for r in rows:
    i, rc, lb, la = r[0], r[1], r[2], r[3]
    s = d / f"summary-{i}.txt"
    if not s.exists():
        print(f"run {i}: no summary"); continue
    t = s.read_text()
    contended = max(float(lb.split()[0]), float(la.split()[0])) > 6
    if rc != "0":
        print(f"run {i} FAILED:", *[l for l in t.splitlines() if l.startswith("FAIL")], sep="\n  ")
    m = re.search(r"tray-ready t_ms=(\d+).*?wall (\d+) ms", t)
    if m:
        tray.append(int(m[1])); wall.append(int(m[2]))
    m = re.search(r"INFO rss_kb app=(\d+) stt_worker=(\d+)", t)
    if m:
        rss_app.append(int(m[1])); rss_w.append(int(m[2]))
    # A cancelled dictation leaves 0 in these columns; a real paste is never 0 ms (150 ms modifier grace).
    ms = [int(x) for x in re.findall(r"release_to_paste_ms=(\d+)", t) if int(x) > 0]
    comps += [c for c in (tuple(map(int, x)) for x in re.findall(r"t_tail_ms=(\d+) t_rules_ms=(\d+) t_llm_ms=\S+ t_paste_ms=(\d+)", t)) if c[2] > 0]
    if skip_first and i == "1":
        print(f"run 1 (first use of binary) release_to_paste={ms} load={lb}/{la}")
        continue
    lat += ms
    if not contended:
        lat_unc += ms
    print(f"run {i} rc={rc} load {lb} -> {la}{' CONTENDED' if contended else ''} r2p={ms}")
print("release_to_paste_ms all:", stats(lat))
print("release_to_paste_ms uncontended:", stats(lat_unc))
if comps:
    for n, k in enumerate(["t_tail", "t_rules", "t_paste"]):
        print(f"  {k}_ms:", stats([c[n] for c in comps]))
print("tray_ready_t_ms (from main):", stats(tray))
print("launch wall_ms (exec -> tray-ready seen, 100 ms poll):", stats(wall))
print("rss_kb app after dictations:", stats(rss_app))
print("rss_kb stt_worker after dictations:", stats(rss_w))
