#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["whisper-normalizer==1.1.1"]
# ///
"""One command for the speech benchmark.

    bench/stt/bench.py run   <work-dir> <model> [key=value ...]   decode, then print the scores
    bench/stt/bench.py table <work-dir> [filter]                  one row per finished run
    bench/stt/bench.py pair  <work-dir> <run A> <run B>           B against A on the clips both have, with intervals

Runs use the core fixtures (about 100 minutes of speech); fixtures=all takes every clip.
Keys: compute=gpu|cpu policy=worker|worker,pause=..,min=..,whole=0|raw lang=auto|en style=verbatim|clean (raw only)
sets=a,b limit=N vocab=file. A run with the same keys is not repeated unless force=1. The binary is $VF_BENCH; $HEAVY
wraps the decode if set, for example HEAVY="taskset -c 0-2 nice" for three threads.
"""
import json, os, re, shlex, shutil, subprocess, sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import score as S

SPEECH = "dictation,dictation-fan,whispered,indian-english,accents,technical,disfluent,dictation-noise5db"


# Every nth clip of a set in the core fixtures.
CORE = {"dictation": 2, "indian-english": 2, "accents": 2, "technical": 3, "disfluent": 2, "dictation-noise5db": 2}


def fixtures(work, which):
    if which == "all":
        return work / "manifest.jsonl"
    seen, out = {}, []
    for r in S.load(work / "manifest.jsonl"):
        seen[r["set"]] = seen.get(r["set"], -1) + 1
        if seen[r["set"]] % CORE.get(r["set"], 1) == 0:
            out.append(json.dumps(r, ensure_ascii=False))
    path = work / "manifest-core.jsonl"
    path.write_text("\n".join(out) + "\n")
    return path


def gpu_state():
    if not shutil.which("nvidia-smi"):
        return ""
    r = subprocess.run(["nvidia-smi", "--query-gpu=utilization.gpu,memory.used", "--format=csv,noheader"], capture_output=True, text=True)
    return r.stdout.strip()


def run(work, model, kv):
    kv = {"compute": "gpu", "lang": "auto", "style": "verbatim", "policy": "worker", "sets": SPEECH, "fixtures": "core", **kv}
    force, which = kv.pop("force", None), kv.pop("fixtures")
    name = "__".join([model] + [f"{k}={v}" for k, v in sorted(kv.items()) if (k, v) != ("sets", SPEECH)] + (["all"] if which == "all" else []))
    name = re.sub(r"[/ ]", "_", name)
    out = work / "runs" / f"{name}.jsonl"
    out.parent.mkdir(exist_ok=True)
    if not out.exists() or force:
        part = out.with_suffix(".part")
        args = shlex.split(os.environ.get("HEAVY", "")) + [os.environ["VF_BENCH"], "run", "--manifest", str(fixtures(work, which)),
                "--model", str(work / "models" / f"{model}.gguf"), "--vad", str(work / "models/silero-vad-v6.2-F32.gguf"), "--out", str(part)]
        if kv["policy"] != "raw":
            args += ["--cache", str(work / f"cache-{model}.jsonl")]
        for k, v in kv.items():
            args += [f"--{k}", v]
        before, load = gpu_state(), os.getloadavg()[0]
        r = subprocess.run(args, capture_output=True, text=True)
        if r.returncode:
            sys.exit(f"{name}: exit {r.returncode}\n{r.stderr[-1500:]}")
        info = json.loads(r.stdout.strip().splitlines()[-1]) if r.stdout.strip() else {}
        out.with_suffix(".info.json").write_text(json.dumps({**info, "gpu_before": before, "gpu_after": gpu_state(), "load": load}))
        part.rename(out)
    return out


def show(work, out):
    man = {r["id"]: r for r in S.load(work / "manifest.jsonl")}
    rows = S.load(out)
    info = out.with_suffix(".info.json")
    print(f"## {out.stem}\n   {info.read_text() if info.exists() else ''}")
    for s, m in S.score(man, rows).items():
        extra = " ".join(f"{k}={m[k]:.1f}" for k in ("end_f1", "comma_f1", "false_breaks", "clean_wer", "entity") if k in m)
        print(f"   {s:19} n={m['clips']:3} WER {m['wer']:5.2f} [{m['lo']:.1f}-{m['hi']:.1f}] nofill {m['wer_nofill']:5.2f} "
              f"audio decoded after release p50/p95/max {m['p50']:.1f}/{m['p95']:.1f}/{m['max']:.1f} s, all {m['work']:.2f}x empty {m['empty']} err {m['errors']} {extra}")
    if any(r["set"] == "hush" for r in rows):
        t, wer, samples = S.hush(man, rows)
        print("   hush", {k: f"{a}/{b}" for k, (a, b) in t.items()}, f"speech WER {wer:.1f}", samples[:6])


def pair(work, a, b):
    man = {r["id"]: r for r in S.load(work / "manifest.jsonl")}
    a, b = ({r["id"]: r for r in S.load(work / "runs" / f"{n}.jsonl")} for n in (a, b))
    sets = sorted({r["set"] for r in a.values()} - {"hush"})
    print("   set                  clips  WER A    B   change               | false sentence ends /1,000 words  A    B   change")
    for name, chosen in [(s, {s}) for s in sets] + [("all with punctuation", {s for s in sets if any(man[i].get("punct") for i in a if a[i]["set"] == s)}), ("all", set(sets))]:
        ids = sorted(i for i in a if i in b and a[i]["set"] in chosen and man[i]["ref"])
        if not ids:
            continue
        wer = S.paired([(S.edits(man[i]["ref"], a[i]["text"]), S.edits(man[i]["ref"], b[i]["text"])) for i in ids], 100)
        ends = [i for i in ids if man[i].get("punct")]
        def fb(i, r):
            c = S.punct(man[i]["ref"], r[i]["text"])
            return c.get("break_new", 0), c.get("n", 0)
        line = f"   {name:20} {len(ids):5}  {wer}"
        print(line + (f"   | {S.paired([(fb(i, a), fb(i, b)) for i in ends], 1000)}" if ends else ""))


if __name__ == "__main__":
    verb, work = sys.argv[1], Path(sys.argv[2]).resolve()
    if verb == "run":
        show(work, run(work, sys.argv[3], dict(a.split("=", 1) for a in sys.argv[4:])))
    elif verb == "pair":
        pair(work, *sys.argv[3:5])
    else:
        for f in sorted((work / "runs").glob("*.jsonl")):
            if len(sys.argv) < 4 or re.search(sys.argv[3], f.stem):
                show(work, f)
