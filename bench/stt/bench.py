#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["whisper-normalizer==1.1.1"]
# ///
"""One command for the speech benchmark.

    bench/stt/bench.py run   <work-dir> <model> [key=value ...]   decode, then print the scores
    bench/stt/bench.py table <work-dir> [filter]                  one row per finished run

Runs use the core fixtures (about 100 minutes of speech); fixtures=all takes every clip.
Keys: compute=gpu|cpu lang=auto|en style=verbatim|clean policy=worker|full|raw|cut=..  sets=a,b limit=N vocab=file cmd=run|app
A run with the same keys is not repeated unless force=1. The binary is $VF_BENCH; $HEAVY wraps the decode if set.
"""
import json, os, re, shlex, subprocess, sys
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
    r = subprocess.run(["nvidia-smi", "--query-gpu=utilization.gpu,memory.used", "--format=csv,noheader"], capture_output=True, text=True)
    return r.stdout.strip()


def run(work, model, kv):
    kv = {"compute": "gpu", "lang": "auto", "style": "verbatim", "policy": "full", "sets": SPEECH, "cmd": "run", "fixtures": "core", **kv}
    force, cmd, which = kv.pop("force", None), kv.pop("cmd"), kv.pop("fixtures")
    name = "__".join([model] + [f"{k}={v}" for k, v in sorted(kv.items()) if (k, v) != ("sets", SPEECH)] + ([cmd] if cmd != "run" else []) + (["all"] if which == "all" else []))
    name = re.sub(r"[/ ]", "_", name)
    out = work / "runs" / f"{name}.jsonl"
    out.parent.mkdir(exist_ok=True)
    if not out.exists() or force:
        part = out.with_suffix(".part")
        args = shlex.split(os.environ.get("HEAVY", "")) + [os.environ["VF_BENCH"], cmd, "--manifest", str(fixtures(work, which)),
                "--model", str(work / "models" / f"{model}.gguf"), "--vad", str(work / "models/silero-vad-v6.2-F32.gguf"), "--out", str(part)]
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
              f"p50/p95/max {m['p50']:.0f}/{m['p95']:.0f}/{m['max']:.0f} ms rtf {m['rtf']:.0f} empty {m['empty']} err {m['errors']} {extra}")
    if any(r["set"] == "hush" for r in rows):
        t, wer, samples = S.hush(man, rows)
        print("   hush", {k: f"{a}/{b}" for k, (a, b) in t.items()}, f"speech WER {wer:.1f}", samples[:6])


if __name__ == "__main__":
    verb, work = sys.argv[1], Path(sys.argv[2]).resolve()
    if verb == "run":
        show(work, run(work, sys.argv[3], dict(a.split("=", 1) for a in sys.argv[4:])))
    else:
        for f in sorted((work / "runs").glob("*.jsonl")):
            if len(sys.argv) < 4 or re.search(sys.argv[3], f.stem):
                show(work, f)
