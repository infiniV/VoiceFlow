#!/usr/bin/env python3
"""Generates VoiceFlow's soft "aurora" cue sounds into app/src-tauri/cues/*.wav.

Each cue is a few detuned sine partials with a slow attack, an exponential tail and a whisper of lowpassed
noise for air. Deterministic (fixed noise seed); rerun after changing a recipe and commit the WAVs.
"""
import math
import random
import struct
import sys
import wave
from pathlib import Path

RATE = 22050
PEAK = 0.22  # about -13 dBFS: quiet beside notification sounds, never clips

# Each note: (start_s, dur_s, f0_hz, f1_hz, gain). Pitch glides f0 -> f1 on an ease-out curve.
CUES = {
    "start": [(0.0, 0.34, 587.3, 880.0, 1.0), (0.06, 0.30, 1174.7, 1760.0, 0.28)],
    "stop": [(0.0, 0.34, 880.0, 587.3, 1.0), (0.04, 0.28, 1760.0, 1174.7, 0.22)],
    "cancel": [(0.0, 0.16, 659.3, 622.3, 0.8), (0.11, 0.26, 523.3, 493.9, 0.9)],
    "busy": [(0.0, 0.12, 784.0, 784.0, 0.7), (0.13, 0.16, 784.0, 784.0, 0.6)],
    "error": [(0.0, 0.42, 440.0, 349.2, 1.0), (0.0, 0.42, 466.2, 370.0, 0.45)],
}


def ease_out(x: float) -> float:
    return 1 - (1 - x) ** 3


def render(notes):
    length = max(s + d for s, d, *_ in notes) + 0.05
    n = int(length * RATE)
    out = [0.0] * n
    rng = random.Random(7)
    for start, dur, f0, f1, gain in notes:
        i0 = int(start * RATE)
        m = int(dur * RATE)
        attack = int(0.035 * RATE)
        phases = [0.0, 0.0, 0.0]
        detune = [1.0, 1.003, 0.997]  # slight chorus: the shimmer of the aurora
        lp = 0.0
        for k in range(m):
            x = k / m
            f = f0 + (f1 - f0) * ease_out(x)
            env = min(1.0, k / attack) * math.exp(-4.2 * x) * (1 - x) ** 0.5
            s = 0.0
            for j, d in enumerate(detune):
                phases[j] += 2 * math.pi * f * d / RATE
                s += math.sin(phases[j]) / len(detune)
            lp += 0.08 * (rng.uniform(-1, 1) - lp)
            s += lp * 0.15
            if i0 + k < n:
                out[i0 + k] += s * env * gain
    peak = max(abs(v) for v in out) or 1.0
    return [v / peak * PEAK for v in out]


def write(path: Path, samples):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", round(v * 32767)) for v in samples))


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "app/src-tauri/cues")
    out.mkdir(parents=True, exist_ok=True)
    for name, notes in CUES.items():
        p = out / f"{name}.wav"
        write(p, render(notes))
        print(f"{p} {p.stat().st_size} bytes")


if __name__ == "__main__":
    main()
