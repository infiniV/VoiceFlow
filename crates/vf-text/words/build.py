"""Rebuilds everyday.txt from SCOWL 2020.12.07 (Kevin Atkinson, http://wordlist.aspell.net).

    curl -LO https://downloads.sourceforge.net/project/wordlist/SCOWL/2020.12.07/scowl-2020.12.07.tar.gz
    echo 5587667caa20c4891390c2d42dbb4d5c4c3f41bee77af1457ece3ba23fb859cc  scowl-2020.12.07.tar.gz | sha256sum -c
    tar xzf scowl-2020.12.07.tar.gz && python3 crates/vf-text/words/build.py scowl-2020.12.07

Takes the words up to size 50 in every English spelling, plus days, months, nationalities and contractions. Personal
names and abbreviations stay out: those are what people teach the app. Lower case, without possessive 's.
"""
import sys
from pathlib import Path

KINDS = {"words", "upper", "contractions"}
SPELLINGS = {"english", "american", "british", "british_z", "australian", "canadian"}
out = set()
for f in Path(sys.argv[1], "final").iterdir():
    spelling, _, kind = f.stem.partition("-")
    if spelling in SPELLINGS and kind in KINDS and int(f.suffix[1:]) <= 50:
        words = f.read_text(encoding="latin-1").split()
        out |= {w.lower().removesuffix("'s") for w in words}
Path(__file__).with_name("everyday.txt").write_text("\n".join(sorted(out)) + "\n", encoding="utf-8")
print(len(out), "words")
