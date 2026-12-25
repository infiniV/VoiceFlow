#!/usr/bin/env python3
"""Turns a WAV into the level file the prototypes replay: RMS per 1/30 s, the shape LevelEvent has. usage: levels.py in.wav out.js"""
import json, sys, wave
import array
w = wave.open(sys.argv[1]); r = w.getframerate(); ch = w.getnchannels()
a = array.array("h", w.readframes(w.getnframes()))[::ch]
n = r // 30
rms = [round((sum(v * v for v in a[i:i + n]) / n) ** 0.5 / 32768, 5) for i in range(0, len(a) - n, n)]
open(sys.argv[2], "w").write("// RMS at 30 Hz from the public-domain JFK inaugural clip (11 s), made by tools/levels.py\nwindow.VF_LEVELS = " + json.dumps(rms) + ";\n")
print(len(rms), max(rms), min(rms))
