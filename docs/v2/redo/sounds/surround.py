"""Throwaway: stereo versions of the "deep" set. Run: python3 surround.py  (writes ./deep-*/*.wav and ./deep-*.wav)

wide  = the orb stays in front, its overtones and a soft room open up to both sides.
orbit = the same, and each note also travels around the head.
Bass stays centred in both, so nothing cancels on a mono speaker.
"""
import wave

import numpy as np

import orb
from orb import RATE

V = orb.VOICES["deep"]
LAG = 0.00065  # seconds between the ears for a sound fully to one side
# where each note travels, -1 = left ear, 1 = right ear
PATHS = {
    "start": [(-1, 0.9)],
    "stop": [(0.9, 0), (0.2, -1)],
    "nothing": [(0, 0), (0, 0)],
    "needs-you": [(-0.9, -0.9), (0.9, 0.9), (-1, 1)],
}
# room = echo energy against the note itself; the orbit needs a dry note or the echo hides where it is
SETS = {"deep-wide": dict(move=0, room=1.10, spread=0.004), "deep-orbit": dict(move=1, room=0.22, spread=0.0)}


def band(x, lo=None, hi=None, order=2):
    n = 2 * x.shape[-1]
    f = np.maximum(np.fft.rfftfreq(n, 1 / RATE), 1e-3)
    g = np.ones_like(f)
    if hi:
        g = g / np.sqrt(1 + (f / hi) ** (2 * order))
    if lo:
        g = g / np.sqrt(1 + (lo / f) ** (2 * order))
    return np.fft.irfft(np.fft.rfft(x, n) * g, n)[..., : x.shape[-1]]


def room(seconds):
    """Two unrelated ears of a small soft room: a few early echoes, then a smooth tail."""
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    rng = np.random.default_rng(11)
    ir = rng.standard_normal((2, n)) * np.exp(-t / (seconds / 5)) * np.clip(t / 0.012, 0, 1) * 0.05
    for ear, taps in enumerate([(0.007, 0.017, 0.029, 0.043), (0.011, 0.021, 0.034, 0.051)]):
        for k, s in enumerate(taps):
            ir[ear, int(s * RATE)] += 0.8 * 0.72**k
    ir = band(ir, lo=130, hi=900)
    return ir / np.sqrt((ir**2).sum(axis=1, keepdims=True))


def travel(x, path, move):
    """Place a mono note between the ears: the far ear hears it later, softer and duller."""
    where = (path[0] + (path[1] - path[0]) * np.clip(np.linspace(0, 1.7, x.shape[-1]), 0, 1)) * move  # arrives before the note fades
    k = np.arange(x.shape[-1], dtype=float)
    ears = []
    for ear, side in enumerate((-1, 1)):
        far = np.clip(-where * side, 0, 1)
        y = np.interp(k - far * LAG * RATE, k, x[ear])
        low = band(y, hi=180)
        ears.append(low * (1 - 0.25 * far) + (y - low) * (1 - 0.72 * far))
    return np.array(ears)


def render(cue, move, room_share, spread):
    notes = orb.CUES["deep"][cue]
    tail = 0.30 if cue == "start" else 0.50  # start stays short so it is gone before you speak
    out = np.zeros((2, int((max(s + d for s, d, *_ in notes) + tail) * RATE)))
    for (start, dur, f0, f1, gain), path in zip(notes, PATHS[cue]):
        ears = np.array([orb.note(V, dur, f0 * k, f1 * k) for k in (1 - spread, 1 + spread)])
        n = min(e.shape[-1] for e in ears)
        centre = band(np.repeat(ears.mean(axis=0, keepdims=True), 2, axis=0), hi=150)
        ears = travel(centre + band(ears, lo=150), path, move) * gain
        i = int(start * RATE)
        out[:, i : i + n] += ears
    ir = room(tail)
    mono = out.mean(axis=0)
    wet = np.array([np.convolve(mono, e)[: out.shape[-1]] for e in ir])
    wet *= np.sqrt((out**2).sum() / 2 / (wet**2).sum(axis=1, keepdims=True))  # as strong as the note, same in each ear
    out = band(out + wet * room_share, hi=V["cut"], order=4)
    fade = int(0.08 * RATE)
    out[:, -fade:] *= 0.5 + 0.5 * np.cos(np.linspace(0, np.pi, fade))
    return out


def loud2(x, floor=0):
    return 10 * np.log10(np.mean([10 ** (orb.loud(e, floor) / 10) for e in x]))


def level(x):
    return 0.65 * loud2(x) + 0.35 * loud2(x, 250)


def sameness(x):
    """1 = both ears hear the same thing (flat), lower = wider. Best match within 1 ms, above the centred bass."""
    a, b = band(x, lo=200)
    m = int(0.001 * RATE)
    best = max(abs(np.dot(a[max(0, d) : len(a) + min(0, d)], b[max(0, -d) : len(b) + min(0, -d)])) for d in range(-m, m + 1))
    return best / np.sqrt((a**2).sum() * (b**2).sum())


def audible_ms(x, below=30):
    e = np.sqrt(np.convolve((x**2).mean(axis=0), np.ones(220) / 220, "same"))
    return np.nonzero(e > e.max() * 10 ** (-below / 20))[0][-1] / RATE * 1000


def write(path, x):
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setparams((2, 2, RATE, 0, "NONE", ""))
        w.writeframes(np.round(np.clip(x.T, -1, 1) * 32767).astype("<i2").tobytes())


if __name__ == "__main__":
    for name, s in SETS.items():
        parts = [np.zeros((2, int(0.15 * RATE)))]
        for cue in orb.CUES["deep"]:
            ref = np.array([orb.read(orb.HERE / "deep" / f"{cue}.wav")] * 2)
            x = render(cue, s["move"], s["room"], s["spread"])
            if not s["move"]:  # a still orb sits dead centre
                x *= 10 ** ((loud2(x) - np.array([[loud2(x[:1])], [loud2(x[1:])]])) / 20)
            x *= 10 ** ((level(ref) - level(x)) / 20)
            x *= min(1, 0.48 / np.abs(x).max())
            write(orb.HERE / name / f"{cue}.wav", x)
            parts += [x, np.zeros((2, int(0.8 * RATE)))]
            folded = np.repeat(x.mean(axis=0, keepdims=True), 2, axis=0)
            print(f"{name:11}{cue:10} audible {audible_ms(x):4.0f} ms (was {audible_ms(ref):3.0f})  peak {np.abs(x).max():.2f}  "
                  f"level vs mono deep {level(x) - level(ref):+.1f} dB  sameness {sameness(x):.2f} (was {sameness(ref):.2f})  "
                  f"on one speaker {level(folded) - level(x):+.1f} dB  left-right {loud2(x[:1]) - loud2(x[1:]):+.1f} dB")
        write(orb.HERE / f"{name}.wav", np.concatenate(parts, axis=1))
