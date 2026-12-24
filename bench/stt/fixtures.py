"""Builds the speech benchmark clips from public, licensed datasets.

    uv run --with pyarrow --with soundfile --with soxr --with numpy bench/stt/fixtures.py <work-dir>

Every source is pinned to a dataset revision, so the same clips come out every time. Writes 16 kHz mono WAVs under
<work-dir>/clips and <work-dir>/manifest.jsonl with one line per clip: id, set, audio, ref (what was said, with
punctuation where the source has it), and optionally clean (the fluent version), punct, entities, group, licence.
"""
import csv, io, json, random, re, sys, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import pyarrow.parquet as pq
import soundfile as sf
import soxr

RATE = 16_000
WORK = Path(sys.argv[1])
RAW, CLIPS = WORK / "raw", WORK / "clips"

# dataset -> (revision, licence)
SOURCES = {
    "hey-lemon/streaming-dictation-asr": ("1aa347ee84acd5f8c83e8d0e23532c2e170062b6", "CC-BY-4.0"),
    "VoiceArena/MonsoonASR-Open-ASR-leaderboard-en-IN": ("bc1da7b42ef6e2853123c97bf6d22067e4802d11", "CC-BY-4.0"),
    "edinburghcstr/edacc": ("d9ae7bd344f0562b766ec93ee5ce8f2f9568ce66", "CC-BY-SA-4.0"),
    "yunqi1766/voice-code-bench": ("43083d88be5f610f514bf4d8977c1d839965a610", "MIT"),
    "nyralabs/disfluency_speech_english": ("723e9e69bfbdc8214a9b8ce8815985e90afcbaa3", "Apache-2.0"),
    "udgamlabs/hush-bench": ("f8785d3ecf6171def7f113dba555b8a963f6226f", "CC0-1.0"),
}


def fetch(ds, path):
    dest = RAW / ds.replace("/", "_") / path
    if not dest.exists():
        dest.parent.mkdir(parents=True, exist_ok=True)
        rev = SOURCES[ds][0]
        part = dest.with_suffix(dest.suffix + ".part")
        with urllib.request.urlopen(f"https://huggingface.co/datasets/{ds}/resolve/{rev}/{path}") as r, open(part, "wb") as f:
            while b := r.read(1 << 20):
                f.write(b)
        part.rename(dest)
    return dest


def fetch_all(ds, paths):
    with ThreadPoolExecutor(8) as ex:
        return list(ex.map(lambda p: fetch(ds, p), paths))


def load(src):
    x, sr = sf.read(src if isinstance(src, Path) else io.BytesIO(src), dtype="float32", always_2d=True)
    x = x.mean(axis=1)
    return x if sr == RATE else soxr.resample(x, sr, RATE)


rows = []


def add(ds, set_, id_, pcm, ref, **kw):
    path = CLIPS / set_ / f"{id_}.wav"
    path.parent.mkdir(parents=True, exist_ok=True)
    sf.write(path, np.clip(pcm, -1, 1), RATE, subtype="PCM_16")
    rows.append({"id": f"{set_}/{id_}", "set": set_, "audio": str(path.resolve()), "ref": ref, "s": round(len(pcm) / RATE, 2),
                 "source": ds, "licence": SOURCES[ds][1], **kw})


def pick(items, n, seed=7):
    items = sorted(items, key=lambda r: str(r["id"]))
    random.Random(seed).shuffle(items)
    return items[:n]


def lemon():
    """Real dictations by one speaker who moves between US, South Asian, British and Irish English."""
    ds = "hey-lemon/streaming-dictation-asr"
    draft = json.loads(fetch(ds, "data/verbatim/draft.json").read_text())
    decisions = json.loads(fetch(ds, "data/verbatim/decisions.json").read_text())
    names = {"en-dictation": "dictation", "en-dictation-noise": "dictation-fan", "en-dictation-whisper": "whispered"}
    fetch_all(ds, [f"data/{c['file']}" for c in draft["clips"]])
    for c in draft["clips"]:
        d = decisions.get(c["id"])
        if not d or not d["reviewed"]:
            continue
        add(ds, names[c["set"]], c["id"].split("/")[1], load(fetch(ds, f"data/{c['file']}")), said(c, d), punct=True)


def said(c, d):
    """The script with the accepted word edits: what the reader really said (the dataset's own rule)."""
    if d["override"] is not None:
        return d["override"]
    ins, at = {}, {}
    for i, p in enumerate(c["proposals"]):
        if d["accepted"].get(str(i)):
            if p["type"] == "ins":
                ins.setdefault(p["at"], []).append(p["words"])
            else:
                at[p["at"]] = p
    out = []
    for k, w in enumerate(c["script"] + [None]):
        out += ins.get(k, [])
        if w is None:
            break
        p = at.get(k)
        if p and p["type"] == "del":
            if out and w[-1] in ".?!" and out[-1][-1] not in ".?!":
                out[-1] = out[-1].rstrip(",") + w[-1]
            continue
        if p and p["type"] == "sub":
            end = w[-1] if w[-1] in ".,?!" and p["words"][-1] not in ".,?!" else ""
            w = p["words"] + end
        out.append(w)
    return " ".join(out)


def table(ds, path, keep):
    f = pq.ParquetFile(fetch(ds, path))
    cols = [c for c in f.schema_arrow.names if c != "audio"]
    meta = f.read(columns=cols).to_pylist()
    chosen = keep([{**r, "row": i, "id": r.get("id", f"{i:05}")} for i, r in enumerate(meta)])
    want, base = {r["row"]: r for r in chosen}, 0
    for g in range(f.num_row_groups):
        n = f.metadata.row_group(g).num_rows
        hit = [i for i in want if base <= i < base + n]
        if hit:
            audio = f.read_row_group(g, columns=["audio"]).column("audio")
            for i in sorted(hit):
                yield want[i], load(audio[i - base].as_py()["bytes"])
        base += n


def indian():
    ds = "VoiceArena/MonsoonASR-Open-ASR-leaderboard-en-IN"
    keep = lambda rs: pick([r for r in rs if r["audio_length_s"] >= 3], 150)
    for r, pcm in table(ds, "data/test-00000-of-00004.parquet", keep):
        add(ds, "indian-english", r["id"], pcm, r["text"], group=r["native_state"])


def accents():
    ds = "edinburghcstr/edacc"

    def keep(rs):
        rs = [r for r in rs if len(re.sub(r"<[^>]+>", "", r["text"]).split()) >= 8]
        return [r for a in sorted({r["accent"] for r in rs}) for r in pick([r for r in rs if r["accent"] == a], 25)]

    for shard, name in [("00001", "856b016d9d438ff3"), ("00005", "9c97c4c4c8d01f82")]:
        for r, pcm in table(ds, f"data/test-{shard}-of-00010-{name}.parquet", keep):
            add(ds, "accents", f"{shard}-{r['id']}", pcm, re.sub(r"<[^>]+>", " ", r["text"]).lower(), group=r["accent"])


def technical():
    ds = "yunqi1766/voice-code-bench"
    meta = [json.loads(l) for l in fetch(ds, "data/metadata.jsonl").read_text().splitlines()][:70]
    fetch_all(ds, [f"data/{m['file_name']}" for m in meta])
    for m in meta:
        entities = [{k: e[k] for k in ("type", "canonical", "acoustic")} for e in m["entities"]]
        add(ds, "technical", m["audio_id"], load(fetch(ds, f"data/{m['file_name']}")), m["transcripts"]["canonical"],
            spoken=m["transcripts"]["acoustic"], entities=entities, punct=True, group=m["speaker"]["accent"])


def disfluent():
    """Switchboard-style speech with fillers, repeats and false starts, plus the fluent version of each clip."""
    ds = "nyralabs/disfluency_speech_english"
    tidy = lambda t: re.sub(r"\s+([,.?!])", r"\1", re.sub(r"\s+", " ", re.sub(r"\[(UH|UM)\]", lambda m: m[1].lower(),
                     re.sub(r"\[(?!UH\]|UM\])[a-z_ ]+\]", "", t, flags=re.I)))).strip()
    keep = lambda rs: pick([r for r in rs if r["duration_in_s"] >= 3], 150)
    for r, pcm in table(ds, "data/test-00000-of-00001.parquet", keep):
        add(ds, "disfluent", r["id"], pcm, tidy(r["verbatim_transcript"]), clean=tidy(r["intended_transcript"]), punct=True)


def hush():
    ds = "udgamlabs/hush-bench"
    aside = {r["id"] for r in csv.DictReader(open(fetch(ds, "holdout.csv"), encoding="utf-8"))}
    clips = [r for r in csv.DictReader(open(fetch(ds, "clips.csv"), encoding="utf-8")) if r["id"] not in aside]
    fetch_all(ds, [r["file"] for r in clips])
    for r in clips:
        add(ds, "hush", r["id"], load(fetch(ds, r["file"])), r["reference"] or "", group=r["category"])


def degraded():
    """The first 40 quiet dictations again: with real-world noise at 5 dB SNR, and 40 dB quieter."""
    ds = "hey-lemon/streaming-dictation-asr"
    noise = np.concatenate([load(Path(r["audio"])) for r in rows if r["set"] == "hush" and r["group"] == "noise" and r["s"] >= 8])
    rng = np.random.default_rng(7)
    for r in [r for r in rows if r["set"] == "dictation"][:40]:
        x = load(Path(r["audio"]))
        at = int(rng.integers(0, len(noise) - len(x)))
        n = noise[at : at + len(x)]
        rms = lambda v: float(np.sqrt(np.mean(v * v)) + 1e-9)
        mix = x + n * rms(x) / rms(n) * 10 ** (-5 / 20)
        name = r["id"].split("/")[1]
        add(ds, "dictation-noise5db", name, mix / max(1.0, float(np.abs(mix).max())), r["ref"], punct=True)
        add(ds, "dictation-faint", name, x * 0.01, r["ref"], punct=True)


def whispered_windows():
    """Ten random 3 to 15 s windows of each whispered dictation. No reference: they count empty and lost text."""
    rnd = random.Random(5)
    for r in [r for r in rows if r["set"] == "whispered"]:
        x, _ = sf.read(r["audio"], dtype="float32")
        for w in range(10):
            n = min(len(x), int(rnd.uniform(3, 15) * RATE))
            at = rnd.randrange(len(x) - n + 1)
            add(r["source"], "whispered-windows", f"{r['id'].split('/')[1]}-{w}", x[at : at + n], "")


def taps():
    """The key pressed by accident: 0.1 to 2.5 s of a quiet or noisy room with nobody talking, one per hush clip."""
    rnd = random.Random(9)
    for r in [r for r in rows if r["set"] == "hush" and r["group"] in ("silence", "noise", "nonverbal")]:
        x, _ = sf.read(r["audio"], dtype="float32")
        n = min(len(x), int(rnd.uniform(0.1, 2.5) * RATE))
        at = rnd.randrange(len(x) - n + 1)
        add(r["source"], "taps", r["id"].split("/")[1], x[at : at + n], "", group=r["group"], at=at)


def taps_heldout():
    """The same for sound the no-voice rule was not tuned on: music, and other parts of the other recordings."""
    rnd = random.Random(21)
    used = {r["id"].split("/")[1]: r for r in rows if r["set"] == "taps"}
    for r in [r for r in rows if r["set"] == "hush" and r["group"] in ("silence", "noise", "nonverbal", "music")]:
        x, _ = sf.read(r["audio"], dtype="float32")
        name = r["id"].split("/")[1]
        if name in used:
            at, end = used[name]["at"], used[name]["at"] + int(used[name]["s"] * RATE) + RATE // 100
            x = max(x[:at], x[end:], key=len)
        n = int(rnd.uniform(0.1, 2.5) * RATE)
        if n <= len(x):
            at = rnd.randrange(len(x) - n + 1)
            add(r["source"], "taps-heldout", name, x[at : at + n], "", group=r["group"])


for step in (lemon, indian, accents, technical, disfluent, hush, degraded, whispered_windows, taps, taps_heldout):
    n = len(rows)
    step()
    print(f"{step.__name__}: {len(rows) - n} clips", file=sys.stderr)
with open(WORK / "manifest.jsonl", "w") as f:
    f.writelines(json.dumps(r, ensure_ascii=False) + "\n" for r in rows)
