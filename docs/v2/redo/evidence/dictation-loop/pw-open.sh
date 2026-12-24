#!/usr/bin/env bash
# Software floor for opening a capture stream: a private PipeWire + WirePlumber with one virtual source.
# No real device, D-Bus or host socket is visible inside the sandbox. pw-record's own start-up is included.
R=$(mktemp -d /tmp/pwsb.XXXXXX); chmod 700 "$R"
cat >"$R/in.sh" <<'IN'
export PIPEWIRE_RUNTIME_DIR=/run/xdg
pipewire >/run/xdg/pw.log 2>&1 & sleep 1
wireplumber >/run/xdg/wp.log 2>&1 & sleep 2
pw-cli create-node adapter '{ factory.name=support.null-audio-sink node.name=vsrc media.class=Audio/Source/Virtual object.linger=true audio.position=[MONO] }' >/dev/null
sleep 1
python3 -I - <<'P'
import subprocess, time
v = []
for i in range(20):
    t = time.monotonic()
    p = subprocess.Popen(["pw-record", "--target", "vsrc", "--rate", "48000", "--channels", "1", "--format", "f32", "--latency", "10ms", "--raw", "-"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    if p.stdout.read(1): v.append((time.monotonic() - t) * 1000)
    p.kill(); p.wait(); time.sleep(.2)
v.sort()
print("n", len(v), "first sample ms p50 %.1f p95 %.1f max %.1f" % (v[len(v)//2], v[int(len(v)*.95)-1], v[-1]) if v else "none")
P
tail -3 /run/xdg/pw.log /run/xdg/wp.log
IN
timeout 60 bwrap --unshare-all --die-with-parent --ro-bind / / --dev /dev --proc /proc --tmpfs /run --tmpfs /tmp --tmpfs /home --bind "$R" /run/xdg \
  --clearenv --setenv PATH /usr/bin --setenv HOME /tmp --setenv XDG_RUNTIME_DIR /run/xdg bash /run/xdg/in.sh
rm -rf "$R"
