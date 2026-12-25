#!/usr/bin/env python3
"""How long a dictation takes, idle and beside the transcript of a long file, and what memory the app then has.

    scripts/speech-latency.py <label> [takes] [words]

Starts its own headless instance with scripts/vf-agent (build it first), so nothing shows or sounds. A take is the first
3.3 s of the JFK clip. Its time is t_tail_ms + t_rules_ms + t_paste_ms of its row: from the release to the text. Memory is
the PSS of the app and its workers, read in the middle of each take. Idle and busy takes come in rounds of five in turn,
so other work on the computer hits both, and the load average is part of the result. With `words` there is no file: the
rounds are with and without the words that the pill shows while somebody talks. VF_AGENT_JFK and vf-agent's variables
apply. Runs on builds with one speech worker and on older ones with two. Prints one JSON object; exits 1 if a
transcript ended during its round.
"""
import json
import os
import shutil
import statistics
import subprocess
import sys
import time
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
AGENT = str(ROOT / "scripts" / "vf-agent")
JFK = os.environ.get("VF_AGENT_JFK") or str(Path.home() / ".cache/voiceflow-test-models/jfk.wav")
MODEL = "cohere-2-nano-q4"
CLIP_SECONDS = 3.3
ROUND = 5


def agent(*args):
    r = subprocess.run([AGENT, *args], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"vf-agent {args[0]}: {r.stderr.strip() or r.stdout.strip()}")
    return r.stdout


def call(command, args=None):
    reply = json.loads(agent("call", command, json.dumps(args or {})))
    if "err" in reply:
        sys.exit(f"{command}: {reply['err']}")
    return reply["ok"]


def cut(source, dest, seconds=None, times=1):
    with wave.open(source) as r:
        params, frames = r.getparams(), r.getnframes()
        pcm = r.readframes(int(r.getframerate() * seconds) if seconds else frames)
    with wave.open(str(dest), "wb") as w:
        w.setparams(params)
        for _ in range(times):
            w.writeframes(pcm)


def pss_mb(app, field="Pss:"):
    """PSS of the app and of each of its speech workers, in MB. `Pss_Anon:` leaves out the model file, whose pages are
    shared with every other process that has it open, another test on this computer too."""
    def one(pid):
        text = Path(f"/proc/{pid}/smaps_rollup").read_text()
        return next(int(line.split()[1]) for line in text.splitlines() if line.startswith(field)) // 1024

    kids = subprocess.run(["pgrep", "-P", str(app), "-f", "stt-worker"], capture_output=True, text=True).stdout.split()
    return [one(app), *map(one, kids)]


def take(clip, app):
    mark = agent("mark").strip()
    agent("ptt", "start", "--audio-file", str(clip))
    time.sleep(1.5)
    memory = pss_mb(app), pss_mb(app, "Pss_Anon:")
    agent("wait", "AudioFileEnd", "--contains", "Dictation", "--since", mark, "--timeout", "30")
    mark = agent("mark").strip()
    agent("ptt", "stop")
    agent("wait", "TakeEvent", "--since", mark, "--timeout", "120")
    row = max(call("history_list", {"query": {"search": None, "offset": 0, "limit": 0}})["items"], key=lambda x: x["id"])
    if row["outcome"] != "Delivered":
        sys.exit(f"a take was not delivered: {row['outcome']}")
    return sum(row.get(k) or 0 for k in ("t_tail_ms", "t_rules_ms", "t_paste_ms")), memory


def main():
    label, takes = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 20
    started = agent("start")
    data = Path(next(line[5:] for line in started.splitlines() if line.startswith("DATA=")))
    os.environ["VF_AGENT_DATA"] = str(data)
    try:
        settings = call("get_settings")
        settings["stt"]["compute"] = "Cpu"
        call("set_settings", {"settings": settings})
        call("select_model", {"id": MODEL})
        app = json.loads((data / "e2e" / "instance.json").read_text())["pid"]
        clip, big = data / "clip.wav", data / "big.wav"
        cut(JFK, clip, seconds=CLIP_SECONDS)
        # 37 minutes, so the transcript outlasts a round.
        cut(JFK, big, times=200)
        recording = call("recording_import", {"path": str(big)})["id"]

        def running():
            """How far the transcript is, or None when it is not running."""
            state = call("recording_get", {"id": recording})["recording"]["transcript"]
            return state["Running"]["progress"] if isinstance(state, dict) and "Running" in state else None

        def until(done, what):
            deadline = time.time() + 120
            while not done():
                if time.time() > deadline:
                    sys.exit(f"{what} never happened")
                time.sleep(0.3)

        take(clip, app)

        def times(runs):
            ms = sorted(t for t, _ in runs)
            return {"p50": round(statistics.median(ms)), "worst": ms[-1], "all": ms}

        if sys.argv[3:] == ["words"]:
            runs, settings = {True: [], False: []}, call("get_settings")
            for nth in range(2 * -(-takes // ROUND)):
                settings["ui"]["live_words"] = nth % 2 == 0
                call("set_settings", {"settings": settings})
                runs[nth % 2 == 0] += [take(clip, app) for _ in range(ROUND)]
            shown = sum(json.loads(line)["event"] == "WordsEvent" for line in (data / "e2e" / "events.jsonl").open())
            print(json.dumps({"label": label, "with_words_ms": times(runs[True]), "without_ms": times(runs[False]), "times_words_came": shown}))
            return 0
        idle, busy, load, still = [], [], [], True
        while len(busy) < takes:
            load.append(round(os.getloadavg()[0], 1))
            idle += [take(clip, app) for _ in range(ROUND)]
            call("recording_transcribe", {"id": recording, "model": None})
            until(running, "the transcript")  # The file is read and the decoding has begun.
            busy += [take(clip, app) for _ in range(ROUND)]
            still = still and running() is not None
            call("recording_cancel_job", {"id": recording})
            until(lambda: running() is None, "the end of the transcript")
            time.sleep(4)  # Its last chunk ends.

        most, own = (max((m[i] for _, m in busy), key=sum) for i in (0, 1))
        report = {
            "label": label,
            "takes": len(busy),
            "load": load,
            "idle_ms": times(idle),
            "busy_ms": times(busy),
            "busy_pss_mb": {"app": most[0], "workers": most[1:], "sum": sum(most)},
            "busy_own_mb": {"app": own[0], "workers": own[1:], "sum": sum(own)},
            "transcript_still_running": still,
        }
        print(json.dumps(report))
        return 0 if still else 1
    finally:
        subprocess.run([AGENT, "stop"], capture_output=True)
        shutil.rmtree(data, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
