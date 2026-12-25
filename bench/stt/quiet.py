"""Takes with a few words and much quiet around them: how often no words come, and what finds them.

    vf-bench words --manifest <clips> ... --out words.jsonl
    python bench/stt/quiet.py make <clips manifest> words.jsonl <out dir> <count> <seed>
    vf-bench probe --windows 0 --manifest <out dir>/m.jsonl ... --out probe.jsonl
    python bench/stt/quiet.py report <out dir>/m.jsonl probe.jsonl

A take is one to three words cut out at the pauses around them, alone, twice, or with other words of the same speaker.
The quiet is the clip's own quietest pause, repeated, or in every third take digital silence. For clips without a word give
their own manifest to `probe` and `report`: every word that is found there is made up.
"""
import json, os, random, re, sys
from collections import Counter
from difflib import SequenceMatcher

import numpy as np
import soundfile as sf

RATE = 16_000
#: Takes of these alone are left out: the text rules remove them anyway.
FILLERS = set("uh um hmm hm mm mhm eh ah oh huh na er erm uhm".split())
norm = lambda t: re.findall(r"[^\W_]+(?:'[^\W_]+)*", t.lower())
rows = lambda path: [json.loads(line) for line in open(path)]
at = lambda ms: int(ms * RATE / 1000)


def phrases(manifest, words):
    """Runs of words with at least 300 ms of pause on both sides, and the quietest pause of their clip."""
    audio, out = {r["id"]: r["audio"] for r in rows(manifest)}, []
    for r in rows(words):
        groups = []
        for w in r["words"]:
            if groups and w[0] - groups[-1][-1][1] < 350:
                groups[-1].append(w)
            else:
                groups.append([w])
        ends = [0] + [g[-1][1] for g in groups]
        starts = [g[0][0] for g in groups] + [r["audio_ms"]]
        gaps = list(zip(ends, starts))
        if not any(b - a >= 700 for a, b in gaps):
            continue
        pcm = sf.read(audio[r["id"]], dtype="float32", always_2d=True)[0].mean(1)
        rooms = [pcm[at(a + 180) : at(b - 150)] for a, b in gaps if b - a >= 700]
        room = min((q for q in rooms if len(q) >= 4000), key=lambda q: float((q**2).mean()), default=None)
        for g, before, after in zip(groups, gaps, gaps[1:]):
            (a, _, _), (_, b, _) = g[0], g[-1]
            text = " ".join(w[2] for w in g)
            fits = len(g) <= 5 and 350 <= b - a <= 2500 and min(before[1] - before[0], after[1] - after[0]) >= 300
            if room is not None and fits and not FILLERS.issuperset(norm(text)):
                out.append({"id": r["id"], "text": text, "n": len(g), "pcm": pcm[at(max(0, a - 120)) : at(b + 150)], "room": room})
    return out


def tile(room, n, rng):
    out, i = np.zeros(n + len(room), np.float32), 0
    ramp = np.linspace(0, 1, min(800, len(room) // 4))
    while i < n:
        r = room[:: rng.choice((1, -1))].copy()
        if i:
            r[: len(ramp)] *= np.sqrt(ramp)
        r[-len(ramp) :] *= np.sqrt(1 - ramp)
        out[i : i + len(r)] += r[: len(out) - i]
        i += len(r) - len(ramp)
    return out[:n]


def make(manifest, words, out, count, seed):
    os.makedirs(out, exist_ok=True)
    every, rng = phrases(manifest, words), random.Random(int(seed))
    short = [p for p in every if p["n"] <= 3]
    with open(f"{out}/m.jsonl", "w") as f:
        for i in range(int(count)):
            p, kind = rng.choice(short), rng.choice(("one", "two", "other"))
            others = [q for q in every if q["id"] == p["id"] and q is not p]
            if kind == "other" and not others:
                kind = "two"
            said = {"one": lambda: [p], "two": lambda: [p, p], "other": lambda: rng.sample([p, rng.choice(others)], 2)}[kind]()
            room = rng.random() < 2 / 3
            quiet = lambda s: tile(p["room"], int(s * RATE), rng) if room else np.zeros(int(s * RATE), np.float32)
            lead, gap, tail = rng.uniform(0.1, 3), rng.uniform(0.6, 3), rng.uniform(0.1, 4)
            x = [quiet(lead)]
            for k, q in enumerate(said):
                x += [quiet(gap), q["pcm"]] if k else [q["pcm"]]
            x = np.concatenate([*x, quiet(tail)])
            path = os.path.abspath(f"{out}/{i}.wav")
            sf.write(path, x, RATE, subtype="PCM_16")
            voice = sum(len(q["pcm"]) for q in said) / len(x)
            row = {"id": str(i), "set": kind, "audio": path, "ref": " ".join(q["text"] for q in said), "voice": voice, "lead": lead, "gap": gap, "tail": tail}
            f.write(json.dumps(row) + "\n")


def grade(ref, text):
    a, b = norm(ref), norm(text)
    if not b:
        return "nothing"
    close = SequenceMatcher(None, "".join(a), "".join(b)).ratio() >= 0.6
    return "right" if a == b else "close" if close else "wrong"


def report(manifest, probe):
    clips = {r["id"]: r for r in rows(manifest)}
    takes = [{**clips[r["id"]], **r} for r in rows(probe)]
    lost = [r for r in takes if not norm(r["text"])]
    share = lambda rs: f"{sum(not norm(r['text']) for r in rs)}/{len(rs)} = {100 * sum(not norm(r['text']) for r in rs) / max(1, len(rs)):.1f}%"
    print("no words:", share(takes), {s: share([r for r in takes if r["set"] == s]) for s in dict.fromkeys(r["set"] for r in takes)})
    for a, b in ((0, 0.1), (0.1, 0.2), (0.2, 0.3), (0.3, 0.4), (0.4, 1.1)) if "voice" in takes[0] else ():
        print(f"   voice in {100 * a:.0f} to {min(100, 100 * b):.0f}% of the take:", share([r for r in takes if a <= r["voice"] < b]))
    again = [r for r in lost if r["parts"]]
    print("a voice was heard in", len(again), "of the", len(lost), "without words. A second look gives:")
    shipped = lambda r: " ".join(p["text_500ms"] for p in r["parts"] if p["voiced_ms"] >= 300 and r["audio_ms"] >= 2500)
    looks = {k: lambda r, k=k: r["retries"][k] for k in (again[0]["retries"] if again else ())} | {"shipped": shipped}
    for name, look in looks.items():
        print(f"   {name:12}", dict(Counter(grade(r.get("ref", ""), look(r)) for r in again)))


if __name__ == "__main__":
    {"make": make, "report": report}[sys.argv[1]](*sys.argv[2:])
