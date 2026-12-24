"""Clips that try to make a model return nothing: 40 clean dictations cut to 3-14 s, each under 16 mic and room faults.

    uv run --with soundfile --with numpy --with scipy bench/stt/stress.py <work-dir>     writes manifest-stress.jsonl
"""
import json, sys
from pathlib import Path
import numpy as np, soundfile as sf
from scipy.signal import butter, sosfilt, fftconvolve

W = Path(sys.argv[1]).resolve()
rows = [json.loads(l) for l in open(W / "manifest.jsonl")]
rng = np.random.default_rng(11)
R = 16000
base = [r for r in rows if r["set"] in ("dictation", "technical", "indian-english")]
base = [base[i] for i in rng.permutation(len(base))[:40]]
noise = np.concatenate([sf.read(r["audio"], dtype="float32")[0] for r in rows if r["set"] == "hush" and r["group"] == "noise" and r["s"] >= 8][:80])
rms = lambda v: float(np.sqrt(np.mean(v * v)) + 1e-9)


def at_snr(x, n, db):
    y = x + n[: len(x)] * rms(x) / rms(n[: len(x)]) * 10 ** (-db / 20)
    return y / max(1.0, np.abs(y).max())


def band(x, lo, hi):
    return sosfilt(butter(6, [lo, hi], "bandpass", fs=R, output="sos"), x).astype("float32")


def room(x):
    n = int(0.9 * R)
    h = rng.standard_normal(n) * np.exp(-np.arange(n) / (0.13 * R))
    h[0] = 6
    y = fftconvolve(x, h)[: len(x)]
    return y / np.abs(y).max() * 0.5


t = lambda x: np.arange(len(x)) / R
z = lambda s: np.zeros(int(s * R), "float32")
real = lambda x: noise[(k := int(rng.integers(0, len(noise) - len(x)))) : k + len(x)]
FAULTS = {
    "plain": lambda x: x,
    "gain-50db": lambda x: x * 10 ** (-50 / 20),
    "gain-65db": lambda x: x * 10 ** (-65 / 20),
    "clipped+24db": lambda x: np.clip(x / np.abs(x).max() * 16, -1, 1),
    "dc-offset": lambda x: np.clip(x * 0.5 + 0.3, -1, 1),
    "phone-band": lambda x: band(x, 300, 3400),
    "muffled": lambda x: band(x, 60, 1200),
    "lead-1.5s-zero": lambda x: np.concatenate([z(1.5), x]),
    "tail-5s-zero": lambda x: np.concatenate([x, z(5)]),
    "tail-5s-noise": lambda x: np.concatenate([x, real(z(5)) * 0.05]),
    "lead-3s-noise": lambda x: np.concatenate([real(z(3)) * 0.3, x]),
    "white-0db": lambda x: at_snr(x, rng.standard_normal(len(x)).astype("float32"), 0),
    "noise-0db": lambda x: at_snr(x, real(x), 0),
    "noise-minus5db": lambda x: at_snr(x, real(x), -5),
    "hum-minus6db": lambda x: at_snr(x, np.sin(2 * np.pi * 50 * t(x)) + 0.5 * np.sin(2 * np.pi * 150 * t(x)), -6),
    "far-room": room,
}
out = []
for r in base:
    x = sf.read(r["audio"], dtype="float32")[0]
    n = min(len(x), int(rng.uniform(3, 14) * R))
    k = int(rng.integers(0, len(x) - n + 1))
    for name, f in FAULTS.items():
        p = W / "clips" / "stress" / name / (r["id"].replace("/", "_") + ".wav")
        p.parent.mkdir(parents=True, exist_ok=True)
        sf.write(p, np.clip(f(x[k : k + n]), -1, 1), R, subtype="FLOAT")
        out.append({"id": f"{name}/{r['id']}", "set": name, "audio": str(p), "ref": "", "s": n / R})
(W / "manifest-stress.jsonl").write_text("".join(json.dumps(o) + "\n" for o in out))
print(len(out))
