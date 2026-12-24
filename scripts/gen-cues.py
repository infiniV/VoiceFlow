#!/usr/bin/env python3
"""Makes VoiceFlow's sounds, the "Orbit" set, into app/src-tauri/cues/*.wav. Needs numpy.

  scripts/gen-cues.py           write the files
  scripts/gen-cues.py --check   fail unless this script makes exactly the files that are committed

One voice for all four, so the number of notes, their lengths and their direction tell them apart: start is one note,
stop is two and falls, nothing (cancelled) is two equal low ones, needs-you (nothing was pasted) is three and rises.
Each note travels around the head, and the bass stays centred so that nothing cancels on one speaker. The operator chose
this set by ear on 2026-12-24; docs/v2/redo/sounds holds the studies it came from. Do not tune it without them.
"""
import io
import sys
import wave
from pathlib import Path

import numpy as np

RATE = 22050
CUES = Path(__file__).resolve().parent.parent / "app/src-tauri/cues"

PARTIALS = (1, 0.62, 0.34, 0.12)  # harmonics 1 to 4
SUB = 0.45  # one octave down
ATTACK = 0.030
DECAY = 3.0
DRIVE = 1.7
CUT_HZ = 1100
ROOM = 0.22  # echo against the note itself; more would hide where the note is
LAG = 0.00065  # seconds between the ears for a sound fully to one side

# Notes are (start_s, dur_s, from_hz, to_hz, gain); a path is where each note travels, -1 = left ear, 1 = right ear.
# `level` makes all four as loud as the set the operator heard.
SOUNDS = {
    "start": dict(
        notes=[(0, 0.28, 110, 147, 1)],
        paths=[(-1, 0.9)],
        tail=0.30,  # short, so it is gone before you speak
        level=0.2643360280067802,
    ),
    "stop": dict(
        notes=[(0, 0.20, 147, 143, 0.85), (0.14, 0.36, 98, 95, 1)],
        paths=[(0.9, 0), (0.2, -1)],
        tail=0.50,
        level=0.24086354348293967,
    ),
    "nothing": dict(
        notes=[(0, 0.14, 87, 85, 0.9), (0.18, 0.19, 87, 85, 0.9)],
        paths=[(0, 0), (0, 0)],
        tail=0.50,
        level=0.44317420036668104,
    ),
    "needs-you": dict(
        notes=[(0, 0.17, 110, 110, 0.8), (0.18, 0.17, 131, 131, 0.9), (0.36, 0.38, 165, 165, 1)],
        paths=[(-0.9, -0.9), (0.9, 0.9), (-1, 1)],
        tail=0.50,
        level=0.21095178007986082,
    ),
}


def band(x, lo=None, hi=None, order=2):
    n = 2 * x.shape[-1]
    f = np.maximum(np.fft.rfftfreq(n, 1 / RATE), 1e-3)
    g = np.ones_like(f)
    if hi:
        g = g / np.sqrt(1 + (f / hi) ** (2 * order))
    if lo:
        g = g / np.sqrt(1 + (lo / f) ** (2 * order))
    return np.fft.irfft(np.fft.rfft(x, n) * g, n)[..., : x.shape[-1]]


def note(dur, f0, f1):
    t = np.arange(int(dur * RATE)) / RATE
    phase = 2 * np.pi * np.cumsum(f1 + (f0 - f1) * np.exp(-t / (dur * 0.22))) / RATE
    x = SUB * np.sin(phase / 2)
    lift = max(1.0, (200 / f1) ** 1.1)  # small speakers drop the lowest octave, so low notes carry more overtones
    for i, level in enumerate(PARTIALS):  # the brighter ones fade first
        x += (level * lift if i else level) * np.sin(phase * (i + 1)) * np.exp(-i * 2.2 * t / dur)
    rise = np.clip(t / ATTACK, 0, 1)
    fall = np.clip((dur - t) / (dur * 0.45), 0, 1)
    env = (0.5 - 0.5 * np.cos(np.pi * rise)) * np.exp(-DECAY * t / dur) * (0.5 - 0.5 * np.cos(np.pi * fall))
    return np.tanh(DRIVE * x) * env


def room(seconds):
    """Two unrelated ears of a small soft room: a few early echoes, then a smooth tail."""
    n = int(seconds * RATE)
    t = np.arange(n) / RATE
    ir = np.random.default_rng(11).standard_normal((2, n))
    ir = ir * np.exp(-t / (seconds / 5)) * np.clip(t / 0.012, 0, 1) * 0.05
    for ear, taps in enumerate([(0.007, 0.017, 0.029, 0.043), (0.011, 0.021, 0.034, 0.051)]):
        for k, s in enumerate(taps):
            ir[ear, int(s * RATE)] += 0.8 * 0.72**k
    ir = band(ir, lo=130, hi=900)
    return ir / np.sqrt((ir**2).sum(axis=1, keepdims=True))


def travel(x, path):
    """Places a mono note between the ears: the far ear hears it later, softer and duller."""
    n = x.shape[-1]
    where = path[0] + (path[1] - path[0]) * np.clip(np.linspace(0, 1.7, n), 0, 1)  # arrives before the note fades
    k = np.arange(n, dtype=float)
    ears = []
    for side in (-1, 1):
        far = np.clip(-where * side, 0, 1)
        y = np.interp(k - far * LAG * RATE, k, x)
        low = band(y, hi=180)
        ears.append(low * (1 - 0.25 * far) + (y - low) * (1 - 0.72 * far))
    return np.array(ears)


def render(notes, paths, tail, level):
    out = np.zeros((2, int((max(s + d for s, d, *_ in notes) + tail) * RATE)))
    for (start, dur, f0, f1, gain), path in zip(notes, paths):
        x = note(dur, f0, f1)
        i = int(start * RATE)
        out[:, i : i + len(x)] += travel(band(x, hi=150) + band(x, lo=150), path) * gain
    mono = out.mean(axis=0)
    wet = np.array([np.convolve(mono, ear)[: out.shape[-1]] for ear in room(tail)])
    wet *= np.sqrt((out**2).sum() / 2 / (wet**2).sum(axis=1, keepdims=True))  # as strong as the note in each ear
    out = band(out + wet * ROOM, hi=CUT_HZ, order=4)
    fade = int(0.08 * RATE)
    out[:, -fade:] *= 0.5 + 0.5 * np.cos(np.linspace(0, np.pi, fade))
    return out * level


def wav(x):
    file = io.BytesIO()
    with wave.open(file, "wb") as w:
        w.setparams((2, 2, RATE, 0, "NONE", ""))
        w.writeframes(np.round(np.clip(x.T, -1, 1) * 32767).astype("<i2").tobytes())
    return file.getvalue()


def main():
    made = {f"{name}.wav": wav(render(**sound)) for name, sound in SOUNDS.items()}
    if sys.argv[1:] == ["--check"]:
        there = {p.name: p.read_bytes() for p in CUES.iterdir()}
        wrong = sorted(n for n in made.keys() | there.keys() if made.get(n) != there.get(n))
        if wrong:
            sys.exit(f"gen-cues: not what scripts/gen-cues.py makes: {', '.join(wrong)}")
        return print(f"gen-cues: {len(made)} files, same bytes")
    if sys.argv[1:]:
        sys.exit("usage: scripts/gen-cues.py [--check]")
    for name, data in made.items():
        (CUES / name).write_bytes(data)
        print(f"{name} {len(data)} bytes")


if __name__ == "__main__":
    main()
