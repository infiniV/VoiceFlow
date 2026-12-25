"""Throwaway: three "orb" cue sets to choose from. Run: python3 orb.py  (writes ./<set>/*.wav and ./<set>.wav)

A note is (start_s, dur_s, from_hz, to_hz, gain). Every cue in a set shares one voice, so only count, direction
and length tell the cues apart: start = one rising, stop = two falling, nothing = two equal low, needs-you = three rising.
"""
import wave
from pathlib import Path

import numpy as np

RATE = 22050
HERE = Path(__file__).resolve().parent
CURRENT = Path("/data/voiceflow-v2/repo/app/src-tauri/cues")

# partials: level of harmonics 1, 2, 3, 4. sub: level one octave down. room: share of soft reverb.
VOICES = {
    "warm": dict(partials=(1, 0.42, 0.16, 0.05), sub=0.25, attack=0.022, decay=3.6, drive=1.1, room=0.16, cut=1500),
    "deep": dict(partials=(1, 0.62, 0.34, 0.12), sub=0.45, attack=0.030, decay=3.0, drive=1.7, room=0.14, cut=1100),
    "drop": dict(partials=(1, 0.22, 0.05, 0.0), sub=0.15, attack=0.012, decay=4.6, drive=1.0, room=0.26, cut=1800),
}
CUES = {
    "warm": {
        "start": [(0, 0.26, 175, 220, 1)],
        "stop": [(0, 0.20, 220, 215, 0.85), (0.13, 0.32, 147, 143, 1)],
        "nothing": [(0, 0.13, 123, 121, 0.9), (0.16, 0.17, 123, 121, 0.9)],
        "needs-you": [(0, 0.16, 165, 165, 0.8), (0.17, 0.16, 196, 196, 0.9), (0.34, 0.36, 247, 247, 1)],
    },
    "deep": {
        "start": [(0, 0.28, 110, 147, 1)],
        "stop": [(0, 0.20, 147, 143, 0.85), (0.14, 0.36, 98, 95, 1)],
        "nothing": [(0, 0.14, 87, 85, 0.9), (0.18, 0.19, 87, 85, 0.9)],
        "needs-you": [(0, 0.17, 110, 110, 0.8), (0.18, 0.17, 131, 131, 0.9), (0.36, 0.38, 165, 165, 1)],
    },
    "drop": {
        "start": [(0, 0.22, 165, 294, 1)],
        "stop": [(0, 0.17, 294, 247, 0.85), (0.13, 0.27, 208, 165, 1)],
        "nothing": [(0, 0.12, 156, 139, 0.9), (0.15, 0.15, 156, 139, 0.9)],
        "needs-you": [(0, 0.14, 165, 196, 0.8), (0.16, 0.14, 196, 233, 0.9), (0.32, 0.30, 247, 311, 1)],
    },
}


def lowpass(x, hz, order=4):
    f = np.fft.rfftfreq(2 * len(x), 1 / RATE)
    return np.fft.irfft(np.fft.rfft(x, 2 * len(x)) / np.sqrt(1 + (f / hz) ** (2 * order)))[: len(x)]


def note(v, dur, f0, f1):
    t = np.arange(int(dur * RATE)) / RATE
    phase = 2 * np.pi * np.cumsum(f1 + (f0 - f1) * np.exp(-t / (dur * 0.22))) / RATE
    x = v["sub"] * np.sin(phase / 2)
    lift = max(1.0, (200 / f1) ** 1.1)  # small speakers drop the lowest octave, so low notes carry more overtones
    for i, level in enumerate(v["partials"]):
        x += (level * lift if i else level) * np.sin(phase * (i + 1)) * np.exp(-i * 2.2 * t / dur)  # brighter partials fade first
    rise = np.clip(t / v["attack"], 0, 1)
    fall = np.clip((dur - t) / (dur * 0.45), 0, 1)
    env = (0.5 - 0.5 * np.cos(np.pi * rise)) * np.exp(-v["decay"] * t / dur) * (0.5 - 0.5 * np.cos(np.pi * fall))
    return np.tanh(v["drive"] * x) * env


def render(voice, notes):
    v = VOICES[voice]
    out = np.zeros(int((max(s + d for s, d, *_ in notes) + 0.10) * RATE))
    for start, dur, f0, f1, gain in notes:
        i, n = int(start * RATE), note(v, dur, f0, f1) * gain
        out[i : i + len(n)] += n
    tail = np.arange(int(0.09 * RATE)) / RATE
    ir = np.random.default_rng(7).standard_normal(len(tail)) * np.exp(-tail / 0.022)
    wet = np.convolve(out, ir / np.sqrt((ir**2).sum()))[: len(out)]
    out = lowpass(out * (1 - v["room"]) + wet * v["room"], v["cut"])
    fade = int(0.03 * RATE)
    out[-fade:] *= np.linspace(1, 0, fade)
    return out


def loud(x, floor_hz=0):
    """Loudest 100 ms in dB, weighted roughly as the ear hears quiet sounds. floor_hz imitates small speakers."""
    f = np.maximum(np.fft.rfftfreq(len(x), 1 / RATE), 1e-3)
    b = 12194**2 * f**3 / ((f**2 + 20.6**2) * np.sqrt(f**2 + 158.5**2) * (f**2 + 12194**2))  # B weighting
    if floor_hz:
        b = b / np.sqrt(1 + (floor_hz / f) ** 6)
    y = np.fft.irfft(np.fft.rfft(x) * b * 1.019, len(x)) ** 2
    w = int(0.1 * RATE)
    return 10 * np.log10(np.convolve(y, np.ones(w) / w).max() + 1e-12)


def centre(x):
    p = np.abs(np.fft.rfft(x)) ** 2
    return (p * np.fft.rfftfreq(len(x), 1 / RATE)).sum() / p.sum()


def write(path, x):
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setparams((1, 2, RATE, 0, "NONE", ""))
        w.writeframes(np.round(np.clip(x, -1, 1) * 32767).astype("<i2").tobytes())


def read(path):
    with wave.open(str(path)) as w:
        assert (w.getframerate(), w.getnchannels()) == (RATE, 1)
        return np.frombuffer(w.readframes(w.getnframes()), "<i2") / 32768


def report(name, cue, x):
    print(f"{name:8}{cue:10}{len(x)/RATE*1000:5.0f} ms  peak {np.abs(x).max():.2f}  centre {centre(x):5.0f} Hz  "
          f"loud {loud(x):6.1f} dB  small speaker {loud(x, 250):6.1f} dB  ends at {abs(x[-1]):.4f}")


def demo(cues):
    gap = np.zeros(int(1.0 * RATE))
    return np.concatenate([np.zeros(int(0.15 * RATE))] + [p for x in cues for p in (x, gap)])


if __name__ == "__main__":
    now = {c: read(CURRENT / f"{c}.wav") for c in ("start", "stop", "cancel", "error")}
    for c, x in now.items():
        report("current", c, x)
    write(HERE / "current.wav", demo(now.values()))
    target = loud(now["start"]) - 3
    for voice, cues in CUES.items():
        done = {}
        for c, notes in cues.items():
            x = render(voice, notes)
            x *= 10 ** ((target - (0.65 * loud(x) + 0.35 * loud(x, 250))) / 20)
            x *= min(1, 0.48 / np.abs(x).max())
            done[c] = x
            write(HERE / voice / f"{c}.wav", x)
            report(voice, c, x)
        write(HERE / f"{voice}.wav", demo(done.values()))
