#!/usr/bin/env python3
"""Tests for the release checks. Builds small stand-in packages from the real bundle config, then breaks them one way at
a time: verify-linux.sh must pass the good set and name the fault in each broken one. Needs no Rust build.

  python3 scripts/release/test_release.py [NAME...]     only tests with NAME in them; also "good", "preflight",
  "manifest" and "workflows"

Needs gcc, dpkg-deb, rpmbuild, rpm2cpio, mksquashfs, node, and app/node_modules (for the licence list).
"""
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TAURI = ROOT / "app/src-tauri"
VERIFY = ROOT / "scripts/release/verify-linux.sh"
DESKTOP = "usr/share/applications"
DOC = "usr/share/doc/voiceflow"
UDEV = "usr/lib/udev/rules.d/70-voiceflow-uinput.rules"
APP_ID = "io.github.infiniv.VoiceFlow"


def run(*cmd, **kw):
    return subprocess.run([str(c) for c in cmd], check=True, capture_output=True, text=True, **kw)


def merged_config(appimage=False):
    """What `tauri bundle` sees: later files win, objects merge, arrays are replaced (RFC 7396)."""

    def merge(a, b):
        if not isinstance(b, dict):
            return b
        out = dict(a) if isinstance(a, dict) else {}
        for k, v in b.items():
            if v is None:
                out.pop(k, None)
            else:
                out[k] = merge(out.get(k), v)
        return out

    conf = {}
    for name in ("tauri.conf.json", "tauri.vulkan.conf.json", "tauri.linux-release.conf.json"):
        conf = merge(conf, json.loads((TAURI / name).read_text()))
    return merge(conf, {"bundle": {"resources": None}}) if appimage else conf


class Stubs:
    """Empty libraries with real names, so the stand-in programs carry real NEEDED entries."""

    def __init__(self, tmp):
        self.dir = tmp / "stubs"
        self.dir.mkdir()
        (self.dir / "e.c").write_text("void vf_stub(void) {}\n")

    def lib(self, soname, out=None, needs=()):
        out = Path(out or self.dir / soname)
        out.parent.mkdir(parents=True, exist_ok=True)
        links = [self.lib(n) for n in needs]
        run("gcc", "-shared", "-fPIC", f"-Wl,-soname,{soname},--no-as-needed", "-o", out, self.dir / "e.c", *links)
        return out

    def program(self, out, needs, channel="release"):
        src = self.dir / "main.c"
        # libappindicator-sys opens this by name; `strings` shows it but NEEDED does not.
        src.write_text('#include <stdio.h>\nint main(void) { puts("libayatana-appindicator3.so.1"); '
                       f'puts("voiceflow-channel={channel}"); return 0; }}\n')
        out.parent.mkdir(parents=True, exist_ok=True)
        links = [self.lib(n) for n in needs]
        run("gcc", "-o", out, src, "-Wl,--no-as-needed,--allow-shlib-undefined", *links)


LINKS = ["libwebkit2gtk-4.1.so.0", "libgtk-3.so.0", "libgtk-layer-shell.so.0", "libpipewire-0.3.so.0", "libasound.so.2",
         "libdbus-1.so.3"]


class Package:
    """One package's files plus what its control data says. A test changes it before `build`."""

    def __init__(self, kind, tmp, stubs, third_party):
        self.kind, self.stubs = kind, stubs
        self.tree = tmp / kind
        self.conf = conf = merged_config(appimage=kind == "AppImage")
        bundle = conf["bundle"]
        linux = bundle["linux"]
        self.name, self.version = conf["productName"], conf["version"]
        self.short, self.long = bundle["shortDescription"], bundle["longDescription"]
        section = linux.get(kind.lower(), {})
        self.depends = list(section.get("depends", []))
        self.recommends = list(section.get("recommends", []))
        self.postinst = section.get("postInstallScript")
        # tauri-cli adds these itself (interface/rust.rs, `depends_deb` and `depends_rpm`).
        if kind == "deb":
            self.depends += ["libayatana-appindicator3-1", "libwebkit2gtk-4.1-0", "libgtk-3-0"]
        elif kind == "rpm":
            self.depends += ["libayatana-appindicator3.so.1()(64bit)", "libwebkit2gtk-4.1.so.0()(64bit)", "libgtk-3.so.0()(64bit)"]

        stubs.program(self.path("usr/bin/voiceflow"), LINKS)
        if kind != "AppImage":
            for soname, needs in {
                "libtranscribe.so.0.6": ["libggml.so.1", "libggml-base.so.1"],
                "libggml.so.1": ["libggml-base.so.1"],
                "libggml-base.so.1": [],
                "libggml-cpu-x64.so": ["libggml-base.so.1"],
                "libggml-vulkan.so": ["libggml-base.so.1", "libvulkan.so.1"],
            }.items():
                stubs.lib(soname, self.path(f"usr/lib/{self.name}/{soname}"), needs)
            stubs.lib("libgsttauriasset.so", self.path(f"usr/lib/{self.name}/gstreamer-1.0/libgsttauriasset.so"),
                      ["libgstreamer-1.0.so.0", "libgstbase-1.0.so.0"])
        for dest, src in section.get("files", {}).items():
            out = self.path(dest)
            if src.startswith("transcribe-libs/"):
                stubs.lib(out.name, out)
            elif src == "third-party-licenses.txt":
                shutil.copy(third_party, out)
            else:
                shutil.copy(TAURI / src, out)
        # The AppImage uses the deb's template (tauri-bundler, linuxdeploy.rs).
        template = linux.get("rpm" if kind == "rpm" else "deb", {}).get("desktopTemplate")
        text = (TAURI / template).read_text() if template else (
            "[Desktop Entry]\nCategories={{categories}}\nComment={{comment}}\nExec={{exec}}\nIcon={{icon}}\n"
            "Name={{name}}\nTerminal=false\nType=Application\n")
        for key, value in {"categories": "Utility;", "comment": self.short, "exec": "voiceflow", "icon": "voiceflow",
                           "name": self.name}.items():
            text = text.replace("{{%s}}" % key, value)
        self.path(f"{DESKTOP}/{self.name}.desktop").write_text(text)
        for size in ("32x32", "128x128"):
            shutil.copy(TAURI / f"icons/{size}.png", self.path(f"usr/share/icons/hicolor/{size}/apps/voiceflow.png"))
        if kind == "AppImage":
            # linuxdeploy brings these in, each with its Debian copyright file.
            for soname in ("libwebkit2gtk-4.1.so.0", "libgtk-3.so.0", "libgtk-layer-shell.so.0", "libdbus-1.so.3",
                           "libayatana-appindicator3.so.1"):  # the last one is tauri-cli's own addition
                stubs.lib(soname, self.path(f"usr/lib/{soname}"))
            self.path("usr/share/doc/libwebkit2gtk-4.1-0/copyright").write_text("LGPL-2.1\n")
            self.path("usr/bin/xdg-open").write_text("#!/bin/sh\n")  # the bundler adds scripts next to the program
            shutil.copy(TAURI / "icons/128x128.png", self.path("voiceflow.png"))
            self.path("AppRun").write_text("#!/bin/sh\n")
            os.symlink(f"{DESKTOP}/voiceflow.desktop", self.path("voiceflow.desktop"))

    def path(self, rel):
        p = self.tree / rel.lstrip("/")
        p.parent.mkdir(parents=True, exist_ok=True)
        return p

    def build(self, out):
        for p in self.tree.rglob("*"):
            if not p.is_symlink():
                p.chmod(0o755 if p.is_dir() or "bin" in p.parts or p.name == "AppRun" else 0o644)
        out.mkdir(exist_ok=True)
        getattr(self, "build_" + self.kind.lower())(out)

    def build_deb(self, out):
        control = self.tree / "DEBIAN"
        control.mkdir()
        fields = [f"Package: {self.name}", f"Version: {self.version}", "Architecture: amd64", "Maintainer: VoiceFlow",
                  f"Depends: {', '.join(self.depends)}"]
        if self.recommends:
            fields.append(f"Recommends: {', '.join(self.recommends)}")
        fields += [f"Description: {self.short}"] + [f" {line}" for line in self.long.splitlines()]
        (control / "control").write_text("\n".join(fields) + "\n")
        if self.postinst:
            shutil.copy(TAURI / self.postinst, control / "postinst")
            (control / "postinst").chmod(0o755)
        run("dpkg-deb", "-Zgzip", "-z1", "--root-owner-group", "-b", self.tree, out / "voiceflow.deb")
        shutil.rmtree(control)

    def build_rpm(self, out):
        top = out / "rpmbuild"
        top.mkdir()
        files = "\n".join("/" + str(p.relative_to(self.tree)) for p in self.tree.rglob("*") if not p.is_dir())
        post = f"%post\n{(TAURI / self.postinst).read_text()}" if self.postinst else ""
        spec = top / "voiceflow.spec"
        spec.write_text(
            f"Name: {self.name}\nVersion: {self.version.replace('-', '~')}\nRelease: 1\nSummary: {self.short}\n"
            f"License: {self.conf['bundle']['license']}\nAutoReqProv: no\n"
            + "".join(f"Requires: {d}\n" for d in self.depends)
            + "".join(f"Recommends: {d}\n" for d in self.recommends)
            + f"%description\n{self.long}\n%install\ncp -a {self.tree}/. %{{buildroot}}/\n{post}\n%files\n{files}\n")
        run("rpmbuild", "-bb", "--define", f"_topdir {top}", "--define", "__os_install_post %{nil}", "--define",
            "debug_package %{nil}", "--define", "_build_id_links none", "--define", "_binary_payload w1.gzdio",
            "--target", "x86_64", spec)
        shutil.move(next(top.rglob("*.rpm")), out / "voiceflow.rpm")
        shutil.rmtree(top)

    def build_appimage(self, out):
        # A type 2 AppImage is an ELF program with a squashfs image appended.
        image = out / "image"
        run("mksquashfs", self.tree, image, "-root-owned", "-noappend", "-quiet", "-no-progress")
        app = out / "voiceflow.AppImage"
        self.stubs.program(app, [])
        with app.open("ab") as f:
            f.write(image.read_bytes())
        app.chmod(0o755)
        image.unlink()


class Fixtures:
    def __init__(self, tmp):
        self.tmp = tmp
        self.licenses = tmp / "third-party-licenses.txt"
        run("node", ROOT / "scripts/release/licenses.mjs", self.licenses)
        self.good = tmp / "good"
        for kind in ("deb", "rpm", "AppImage"):
            self.package(kind).build(self.good)

    def package(self, kind):
        d = Path(tempfile.mkdtemp(dir=self.tmp))
        return Package(kind, d, Stubs(d), self.licenses)

    def verify(self, directory, **env):
        # The stand-ins are linked on this machine, so its own glibc is the floor here.
        env = {"MAX_GLIBC": os.confstr("CS_GNU_LIBC_VERSION").split()[1], **env}
        r = subprocess.run([VERIFY, directory], capture_output=True, text=True, env={**os.environ, **env})
        return r.returncode, r.stdout + r.stderr

    def broken(self, kind, change, **env):
        """The good set with one package swapped for a changed one."""
        pkg = self.package(kind)
        change(pkg)
        d = pkg.tree.parent / "set"
        shutil.copytree(self.good, d)
        (d / f"voiceflow.{kind}").unlink()
        pkg.build(d)
        return self.verify(d, **env)


CASES = []


def case(name, kinds, want, change=lambda p: None, **env):
    for kind in kinds.split():
        CASES.append((f"{kind}: {name}", kind, want, change, env))


def drop(field, text):
    def change(p):
        kept = [d for d in getattr(p, field) if text not in d]
        assert kept != getattr(p, field), f"{text} was never in {p.kind} {field}"
        setattr(p, field, kept)
    return change


def add(rel, text="x\n"):
    return lambda p: p.path(rel).write_text(text)


def remove(rel):
    return lambda p: p.path(rel).unlink()


def sub(rel, old, new):
    def change(p):
        text = p.path(rel).read_text()
        assert old in text, f"{old!r} is not in {rel}"
        p.path(rel).write_text(text.replace(old, new))
    return change


def pad(mb):
    return lambda p: p.path(f"{DOC}/padding").write_bytes(os.urandom(mb * 1_000_000))


case("a dev build", "deb rpm AppImage", "holds a dev build",
     lambda p: p.stubs.program(p.path("usr/bin/voiceflow"), LINKS, channel="dev"))
case("a linked library is not declared", "deb", "libgtk-layer-shell.so.0", drop("depends", "layer-shell"))
case("a linked library is not declared", "rpm", "libgtk-layer-shell.so.0", drop("depends", "layer-shell"))
case("a linked library is not in the image", "AppImage", "libgtk-layer-shell.so.0", remove("usr/lib/libgtk-layer-shell.so.0"))
case("the tray library, opened by name, is not declared", "deb rpm", "libayatana-appindicator3.so.1", drop("depends", "appindicator"))
case("the tray library is not in the image", "AppImage", "libayatana-appindicator3.so.1", remove("usr/lib/libayatana-appindicator3.so.1"))
case("a bundled library needs one nobody mapped", "deb rpm AppImage", "libmystery.so.9",
     lambda p: p.stubs.lib("libtranscribe.so.0.6", p.path(
         "usr/lib/libtranscribe.so.0.6" if p.kind == "AppImage" else "usr/lib/voiceflow/libtranscribe.so.0.6"), ["libmystery.so.9"]))
case("our licence is missing", "deb rpm AppImage", "copyright", remove(f"{DOC}/copyright"))
case("the third-party licences are missing", "deb rpm AppImage", "third-party-licenses.txt", remove(f"{DOC}/third-party-licenses.txt"))
case("the font licence is missing", "deb rpm AppImage", "Jost", sub(f"{DOC}/third-party-licenses.txt", "Jost", "Yost"))
case("the speech runtime licence is missing", "deb rpm AppImage", "ggml authors", sub(f"{DOC}/third-party-licenses.txt", "ggml authors", "x"))
case("the word list licence is missing", "deb rpm AppImage", "SCOWL", sub(f"{DOC}/third-party-licenses.txt", "SCOWL", "x"))
case("a hotkey protocol's notice is missing", "deb rpm AppImage", "vicinae-hotkey-v1", sub(f"{DOC}/third-party-licenses.txt", "vicinae-hotkey-v1", "x"))
case("the bundled browser's licence is missing", "AppImage", "libwebkit2gtk", remove("usr/share/doc/libwebkit2gtk-4.1-0/copyright"))
case("a file outside the allowed paths", "deb rpm", "/opt/voiceflow/x", add("opt/voiceflow/x"))
case("a file outside the allowed paths", "AppImage", "/home/x", add("home/x"))
case("an autostart entry", "deb rpm", "/etc/xdg/autostart/voiceflow.desktop", add("etc/xdg/autostart/voiceflow.desktop"))
case("too big", "deb rpm", " MB > 40", pad(42))
case("too big", "AppImage", " MB > 130", pad(132))
case("built on too new a system", "deb rpm AppImage", "newer than 2.2", MAX_GLIBC="2.2")
case("another version", "deb rpm", "version 1.9.9", lambda p: setattr(p, "version", "1.9.9"))
case("the GPU driver loader is bundled", "deb rpm AppImage", "libvulkan.so.1",
     lambda p: p.stubs.lib("libvulkan.so.1", p.path("usr/lib/libvulkan.so.1" if p.kind == "AppImage" else "usr/lib/voiceflow/libvulkan.so.1")))
case("two Vulkan backends", "AppImage", "2 copies of libggml-vulkan.so",
     lambda p: p.stubs.lib("libggml-vulkan.so", p.path("usr/lib/voiceflow/libggml-vulkan.so")))
case("two launcher entries", "deb rpm", "launcher entries", sub(f"{DESKTOP}/{APP_ID}.desktop", "NoDisplay=true\n", ""))
case("no entry for the portal", "deb rpm", f"{APP_ID}.desktop", remove(f"{DESKTOP}/{APP_ID}.desktop"))
case("the launcher says the package name", "deb rpm AppImage", "Name=VoiceFlow", sub(f"{DESKTOP}/voiceflow.desktop", "Name=VoiceFlow", "Name=voiceflow"))
case("the launcher starts something else", "deb rpm", "Exec", sub(f"{DESKTOP}/voiceflow.desktop", "Exec=voiceflow", "Exec=/build/voiceflow"))
case("no uinput rule", "deb rpm", "uinput rule", remove(UDEV))
case("a wider uinput rule", "deb rpm", "uinput rule", add(UDEV, 'KERNEL=="uinput", MODE="0666"\n'))
case("a uinput rule for everybody", "deb rpm", "gives the device to others", add(UDEV, 'KERNEL=="uinput", MODE="0666"\n'))
case("the uinput rule's risk is not told", "deb rpm", "send key presses", lambda p: setattr(p, "long", "Installs a rule for /dev/uinput."))
case("the uinput rule is not explained", "deb rpm", "description", lambda p: setattr(p, "long", "Local dictation."))
case("the uinput rule is not switched on", "deb rpm", "after install", lambda p: setattr(p, "postinst", None))


def preflight_cases(tmp, check):
    files = ["Cargo.toml", "Cargo.lock", "CHANGELOG.md", "app/package.json", "app/src-tauri/tauri.conf.json",
             "scripts/release/preflight.sh", "scripts/release/notes.sh"]

    def attempt(edit=None, *args):
        d = Path(tempfile.mkdtemp(dir=tmp))
        for f in files:
            (d / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / f, d / f)
        if edit:
            f, old, new = edit
            text = (d / f).read_text()
            assert old in text, f"{old!r} is not in {f}"
            (d / f).write_text(text.replace(old, new, 1))
        r = subprocess.run([d / "scripts/release/preflight.sh", *args], capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    v = json.loads((TAURI / "tauri.conf.json").read_text())["version"]
    check("preflight: the repository", attempt(), 0, f"version={v}")
    check("preflight: the matching tag", attempt(None, f"v{v}"), 0, f"version={v}")
    check("preflight: another tag", attempt(None, "v9.9.9"), 1, "tag v9.9.9")
    json_old, json_new = f'"version": "{v}"', '"version": "9.9.9"'
    toml_old, toml_new = f'version = "{v}"', 'version = "9.9.9"'
    check("preflight: Cargo.toml differs", attempt(("Cargo.toml", toml_old, toml_new)), 1, "versions differ")
    check("preflight: tauri.conf.json differs", attempt(("app/src-tauri/tauri.conf.json", json_old, json_new)), 1, "versions differ")
    check("preflight: package.json differs", attempt(("app/package.json", json_old, json_new)), 1, "versions differ")
    lock = f'name = "voiceflow"\nversion = "{v}"'
    check("preflight: Cargo.lock differs", attempt(("Cargo.lock", lock, lock.replace(v, "9.9.9"))), 1, "versions differ")
    check("preflight: no changelog section", attempt(("CHANGELOG.md", f"## {v}", "## 0.0.1"), f"v{v}"), 1, "CHANGELOG.md")


def workflow_cases(tmp, check):
    def attempt(edit=None):
        d = Path(tempfile.mkdtemp(dir=tmp))
        for f in (ROOT / ".github/workflows").glob("*.yml"):
            shutil.copy(f, d)
        if edit:
            f, old, new = edit
            text = (d / f).read_text()
            assert old in text, f"{old!r} is not in {f}"
            (d / f).write_text(text.replace(old, new, 1))
        r = subprocess.run([ROOT / "scripts/ci/lint-workflows.sh", d], capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    check("workflows: the repository", attempt(), 0, "workflow rules: ok")
    for name, edit, want in [
        ("an action pinned by tag", ("ci.yml", "checkout@3d3c42e5aac5ba805825da76410c181273ba90b1", "checkout@v7"), "pin the action"),
        ("a release on push", ("release.yml", "on:\n", "on:\n  push:\n"), "by hand only"),
        ("a promotion on a schedule", ("promote.yml", "on:\n", 'on:\n  schedule:\n    - cron: "1 1 * * 1"\n'), "by hand only"),
        ("a promotion that skips the small steps", ("promote.yml", '["5", "25", "100"]', '["5", "50", "100"]'), "5, 25, 100"),
        ("a secret in a pull request build", ("ci.yml", "    steps:\n", "    env:\n      K: ${{ secrets.K }}\n    steps:\n"), "need a secret"),
        ("write permission for all jobs", ("ci.yml", "contents: read", "contents: write"), "write permission"),
        ("publishing without an approval", ("release.yml", "    environment: release #", "    #"), "without an environment"),
        ("a release that misses a build", ("release.yml", "!contains(needs.*.result, 'cancelled') && ", ""), "could miss files"),
        ("a shell that ignores failures", ("ci.yml", "shell: bash", "shell: sh"), "shell: bash"),
    ]:
        check(f"workflows: {name}", attempt(edit), 1, want)


def manifest_cases(tmp, check):
    d, key = tmp / "assets", tmp / "updater.key"  # a key for this run only
    d.mkdir()
    pnpm = ["pnpm", "-C", ROOT / "app", "exec", "tauri", "signer"]
    subprocess.run([*pnpm, "generate", "--ci", "-p", "", "-w", key], check=True, capture_output=True)
    pub, real = f"{key}.pub", ROOT / "crates/vf-update/update-key.pub"

    def attempt(*args, out=None):
        r = subprocess.run(["node", ROOT / "scripts/release/updater-manifest.mjs", *args], capture_output=True, text=True)
        if out:
            (tmp / out).write_text(r.stdout)
        return min(r.returncode, 1), r.stdout + r.stderr

    def signed(version, channel_file):
        attempt("release", d, version, "https://example.invalid", out="release.json")
        env = {k: v for k, v in os.environ.items() if not k.startswith("TAURI_")}
        subprocess.run([*pnpm, "sign", "-f", key, "-p", "", tmp / "release.json"], check=True, capture_output=True, env=env)
        return attempt("list", tmp / "release.json", tmp / "release.json.sig", pub, out=channel_file)

    def offer(new, percent, now=None):
        return attempt("rollout", tmp / new, str(percent), pub, *([tmp / now] if now else []))

    for f in ("a.AppImage", "a.deb", "a.rpm", "a_x64-setup.exe"):
        (d / f).write_text(f)
    check("updater manifest: without the macOS build", attempt("release", d, "2.0.0", "https://example.invalid"), 0,
          hashlib.sha256(b"a.deb").hexdigest())
    check("updater manifest: signed, and nobody gets it yet", signed("2.1.0", "v1.json"), 0, '"rollout":{"percent":0}')
    check("updater manifest: signed with another key", attempt("list", tmp / "release.json", tmp / "release.json.sig", other_key(pub, tmp)), 1, "not from the key")
    text = (tmp / "release.json").read_text()
    (tmp / "changed.json").write_text(text.replace("2.1.0", "2.1.1"))
    check("updater manifest: changed after signing", attempt("list", tmp / "changed.json", tmp / "release.json.sig", pub), 1, "not from the key")
    if real.read_text().startswith("No key yet."):
        check("updater manifest: no key in the app", attempt("list", tmp / "release.json", tmp / "release.json.sig", real), 1, "has no key")

    check("updater manifest: a release starts at 5", offer("v1.json", 25), 1, "The next step is 5")
    check("updater manifest: 5 percent", offer("v1.json", 5), 0, '"percent":5')
    check("updater manifest: no step is skipped", offer("v1.json", 100), 1, "The next step is 5")
    shutil.copy(tmp / "v1.json", tmp / "at.json")
    for percent in (5, 25, 100):
        (tmp / "at.json").write_text(offer("v1.json", percent, "at.json")[1])
    check("updater manifest: 5, 25, 100", (0, (tmp / "at.json").read_text()), 0, '"percent":100')
    check("updater manifest: only these steps", offer("v1.json", 50, "at.json"), 1, "percent is 0, 5, 25, 100")
    signed("2.2.0", "v2.json")
    check("updater manifest: the next release starts at 5 too", offer("v2.json", 100, "at.json"), 1, "The next step is 5")
    signed("2.0.9", "v0.json")
    check("updater manifest: an older release", offer("v0.json", 5, "at.json"), 1, "already offered 2.1.0")
    signed("2.1.0-beta.2", "beta.json")
    check("updater manifest: a test version is older than the finished one", offer("beta.json", 5, "at.json"), 1, "already offered 2.1.0")
    stop = attempt("rollout", tmp / "at.json", "0", out="stopped.json")
    check("updater manifest: stopping needs no key", stop, 0, '"percent":0')
    check("updater manifest: after a stop the fix goes to everyone", offer("v2.json", 100, "stopped.json"), 0, '"percent":100')
    (d / "a.deb").unlink()
    check("updater manifest: a package is missing", attempt("release", d, "2.0.0", "https://example.invalid"), 1, "deb")


def other_key(pub, tmp):
    """The same file with one bit of the key turned."""
    comment, key = base64.b64decode(Path(pub).read_text()).decode().splitlines()[:2]
    raw = bytearray(base64.b64decode(key))
    raw[20] ^= 1
    to = tmp / "other.pub"
    to.write_text(base64.b64encode(f"{comment}\n{base64.b64encode(raw).decode()}\n".encode()).decode())
    return to


def main(wanted):
    bad = []  # names; the groups run in threads

    def check(name, result, want_rc, want):
        rc, out = result
        # A broken package has to be refused for its own fault, on a FAIL line.
        lines = out.splitlines() if want_rc == 0 or name.split(": ")[0] in ("preflight", "workflows", "updater manifest") else [l for l in out.splitlines() if l.startswith("FAIL")]
        ok = rc == want_rc and any(want in l for l in lines)
        if not ok:
            bad.append(name)
        print(("PASS " if ok else "FAIL ") + name)
        if not ok:
            print(f"     wanted exit {want_rc} and {want!r}, got exit {rc}:")
            print("\n".join("     " + l for l in out.splitlines() if not l.startswith("PASS")))

    cases = [c for c in CASES if not wanted or any(w in c[0] for w in wanted)]
    if wanted and not cases and not {"preflight", "good", "workflows", "manifest"} & set(wanted):
        sys.exit(f"test_release: no test matches {wanted}")
    if missing := [t for t in ("gcc", "dpkg-deb", "rpmbuild", "rpm2cpio", "mksquashfs", "node", "cargo", "pnpm") if not shutil.which(t)]:
        sys.exit(f"test_release: not installed or not on PATH: {', '.join(missing)}")
    # Every case has its own folder, so they can run side by side. Three at a time leaves the machine usable.
    with tempfile.TemporaryDirectory(prefix="vf-release-test-") as t, ThreadPoolExecutor(3) as pool:
        tmp = Path(t)
        groups = []
        if not wanted or "preflight" in wanted:
            groups.append(pool.submit(preflight_cases, tmp, check))
        if not wanted or "workflows" in wanted:
            groups.append(pool.submit(workflow_cases, tmp, check))
        if not wanted or "manifest" in wanted:
            groups.append(pool.submit(manifest_cases, tmp, check))
        if cases or "good" in wanted:
            fx = Fixtures(tmp)
            check("good packages pass", fx.verify(fx.good), 0, "PASS")
            runs = [(c, pool.submit(fx.broken, c[1], c[3], **c[4])) for c in cases]
            for (name, _, want, _, _), result in runs:
                check(name, result.result(), 1, want)
        for g in groups:
            g.result()
        rule = (ROOT / "packaging/linux/70-voiceflow-uinput.rules").read_text().splitlines()[-1]
        report = (ROOT / "crates/vf-platform/src/report.rs").read_text()
        shown = re.sub(r"\\\n", "", report).replace('\\"', '"')
        check("the packaged uinput rule is the one the app shows", (0 if rule in shown else 1, rule), 0, "uinput")
    print("test_release: " + ("FAILED" if bad else "all passed"))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
