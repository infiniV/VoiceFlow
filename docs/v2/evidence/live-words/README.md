# Live words in the pill

Asked for by the operator on 2026-12-25 (`docs/v2/redo/DECISIONS.md`). All words in the films are made up; `scripts/pill-film.mjs` makes
them again.

- `live-words.webm`, `live-words.png`: holding the key and talking. The picture has a moment of the film every 0.6 s, down and
  then right.
- `live-words-after-a-tap.webm`, `.png`: after a tap, on a white desktop, 84 s into a take. Words stop, and "Tap F9 to finish" is
  back after 4 s.
- `live-words-reduced-motion.webm`, `.png`: no word moves. They fill the line, and a full line starts again.

## Measured on 2026-12-25

On the build machine: 8 processor cores, no graphics card, other work running beside it. Real recordings of people, the shipped
model (Q8), with `vf-bench run --live 1` and `bench/stt/live.py`. Nothing here says how a real graphics card or microphone does.

| What | Result |
|---|---|
| Final text with and without live words | The same byte for byte in 232 of 232 clips, and in the app (`words.change_nothing`) |
| From the start of the voice to the first word | 1.2 s in the middle clip, within 2 s in 45 of 59. The slow ones, up to 6 s, had loud noise or came right after the computer was too busy |
| Longest wait for the next word in a take | About 2 s in the middle clip, pauses included; 6.4 s at worst, with loud noise |
| One look | About 65 ms; the slowest 605 ms, with other work running |
| Time spent looking | 6 to 12 % |
| Words that differ from the final text | 2 to 4 % in plain dictation, 7 % with loud noise, about 17 % in whispers. In "technical" clips 14 %, mostly numbers and spelled names, written out instead of as digits |
| Silence, room noise, key taps (120 clips) | No words, and no look at all |
| Release to text, twenty takes each (Q4, 3.3 s), middle and worst | 152 and 155 ms with, 152 and 425 ms without (`scripts/speech-latency.py words 20 words`) |
| Weakest contrast of the words over a shout | 7.5:1 |

## How it works

`crates/vf-stt/src/preview.rs`. While a take is recorded and nothing else is to do, the worker decodes the last seconds again
and again, about twice a second. A word is shown when two decodes in a row agree on it, and never changes after that. At a pause
the window starts anew, so it stays short. The take itself is decoded as before and never sees any of this.

After two decodes in a row of more than 300 ms the take shows the light alone. The next take tries one decode without showing
anything, and goes on with words if it was fast.

While a long file or a meeting is being written down, that work comes first and the pill shows no words.
