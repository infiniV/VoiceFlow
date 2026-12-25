#!/usr/bin/env python3
"""Whether an installed VoiceFlow for Windows brings the C++ runtime it needs.

  runtime-dlls.py DIR     DIR is the installed folder
  runtime-dlls.py --test

Tauri's bundler copies every file of Visual Studio's Microsoft.VC*.CRT folder, whatever those are called this year. So
this asks the programs instead: each names the libraries it loads, and those of the C++ runtime have to be beside it.
"""
import re
import sys
import tempfile
from pathlib import Path

RUNTIME = re.compile(rb"(?<![\w.-])(?:vcruntime|msvcp|concrt|vccorlib|vcomp)\d+\w*\.dll", re.I)


def problems(folder):
    files = {p.name.lower(): p for p in folder.iterdir() if p.suffix.lower() in (".exe", ".dll")}
    if "voiceflow.exe" not in files:
        return [f"no voiceflow.exe in {folder}: {sorted(files)}"]
    wanted = {}
    for name, path in files.items():
        for m in RUNTIME.findall(path.read_bytes()):
            wanted.setdefault(m.decode().lower(), set()).add(name)
    wanted = {dll: by for dll, by in wanted.items() if by != {dll}}
    print(f"needed: {sorted(wanted) or 'nothing'}; in the folder: {sorted(files)}")
    return [f"{dll} is not in the folder, and {', '.join(sorted(by))} needs it" for dll, by in sorted(wanted.items()) if dll not in files]


def test():
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        assert "no voiceflow.exe" in problems(d)[0]
        (d / "voiceflow.exe").write_bytes(b"MZ\0KERNEL32.dll\0")
        assert problems(d) == [], "a program with the runtime built in needs nothing"
        (d / "ggml.dll").write_bytes(b"MZ\0VCRUNTIME140_1.dll\0MSVCP140.dll\0")
        assert len(problems(d)) == 2 and "ggml.dll needs it" in problems(d)[0]
        for name in ("vcruntime140_1.dll", "msvcp140.dll"):
            (d / name).write_bytes(b"MZ\0" + name.encode() + b"\0")
        assert problems(d) == []
    print("runtime dlls: ok")


if sys.argv[1:] == ["--test"]:
    test()
elif len(sys.argv) == 2:
    sys.exit("\n".join(problems(Path(sys.argv[1]))) or None)
else:
    sys.exit(__doc__)
