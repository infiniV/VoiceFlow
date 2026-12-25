#!/usr/bin/env python3
"""Writes tokens.json from tokens.css and fails if a text colour drops under 4.5:1 or a control edge under 3:1."""
import json, re, sys
from pathlib import Path
d = Path(__file__).resolve().parent.parent; s = re.sub(r"/\*.*?\*/", "", (d / "tokens.css").read_text(), flags=re.S)
grab = lambda b: {k: v.strip() for k, v in re.findall(r"--([\w-]+):\s*([^;]+);", b)}
i, k = s.index(":root {"), s.index(".dark {"); e = s.index("}", k)
light, dark, pill = grab(s[i:k]), grab(s[k:e]), grab(s[e:])
def lum(h):
    c = [int(h[n:n + 2], 16) / 255 for n in (1, 3, 5)]; c = [x / 12.92 if x <= .03928 else ((x + .055) / 1.055) ** 2.4 for x in c]
    return .2126 * c[0] + .7152 * c[1] + .0722 * c[2]
def ratio(a, b): a, b = sorted((lum(a), lum(b)), reverse=True); return round((a + .05) / (b + .05), 1)
bad, table = 0, {}
for n, t in (("light", light), ("dark", {**light, **dark})):
    for fg, bg, least in (("ink", "paper", 4.5), ("ink-2", "paper", 4.5), ("ink-2", "raised", 4.5), ("blue", "paper", 4.5), ("alert", "paper", 4.5), ("ink", "select", 4.5), ("paper", "ink", 4.5), ("field", "paper", 3), ("a-body", "paper", 3), ("a-hem", "paper", 3)):
        r = ratio(t[fg], t[bg]); table[f"{n} {fg} on {bg}"] = r; bad += r < least
table["pill ink"] = ratio(pill["pill-ink"], pill["pill"]); table["pill ink-2"] = ratio(pill["pill-ink-2"], pill["pill"])
(d / "tokens.json").write_text(json.dumps({"light": light, "dark": dark, "pill": pill, "contrast": table}, indent=1) + "\n")
print(f"{len(table)} pairs, {bad} below the limit"); sys.exit(bad > 0)
