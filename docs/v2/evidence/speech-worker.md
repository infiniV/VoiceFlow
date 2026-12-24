# One speech worker

Measured on 2026-12-24 on the build machine: 8 cores, on the CPU, Cohere Nano Q4, shared with another builder. "Before" is
v2-next at `8d235c7` with two workers, "after" is the U15 branch.

## From release to text, beside a transcript

20 idle and 20 busy takes of 3.3 s, five of each in turn, while a file of 37 minutes is transcribed. Milliseconds.

| Run | Build | Load average | Idle p50 | Idle worst | Busy p50 | Busy worst |
|---|---|---|---|---|---|---|
| 1 | before | 3.5 to 6.8 | 152 | 201 | 634 | 1545 |
| 1 | after | 1.8 to 6.3 | 152 | 2011 | 154 | 598 |
| 2 | before | 4.1 to 7.6 | 188 | 1763 | 628 | 2204 |
| 2 | after | 2.7 to 9.8 | 159 | 2125 | 152 | 664 |

- The median is the same idle and busy. The worst busy take is not within 300 ms of the idle median. It is well under the
  worst idle take of the same run.
- The slow idle takes are in both builds. With takes of both builds in turn (18 each), the worst were 762 and 735 ms before,
  900 and 353 ms after, medians 137 and 134. The extra time is in the decode itself. The likely cause is the other work on the
  machine; that is not proven.
- Meeting chunks stay at up to 28 s. A release stops the running chunk, which is decoded again afterwards, so its
  length does not decide how long a take waits: 152 to 154 ms busy against 152 to 159 idle.

## Memory

Run 2, the most seen in a take beside the transcript, in MB.

| | App | Workers | Sum |
|---|---|---|---|
| PSS before | 55 | 283 + 632 | 970 |
| PSS after | 63 | 637 | 700 |
| Without mapped files, before | 13 | 110 + 458 | 581 |
| Without mapped files, after | 13 | 296 | 309 |

- Run 1 had PSS 853 before and 695 after. So PSS falls by 18 to 28%, and the memory the processes own by 47%.
- PSS falls less because two workers on the CPU already shared the model file (317 MB). Another test on the machine had it open
  too, which makes every PSS here a little low.
- About 142 MB of the rest is the 37 minutes of audio, held as samples.

## The second decode without the voice gate

It is gone. Would a whispered take have needed it? The old code, live path against second try, Nano Q8:

| Whispered takes | Count | Live text empty | Of these, the second try had text |
|---|---|---|---|
| Short | 240 | 14 | 0 |
| Windows, as edited in experiments of M1 | 40 | 0 | 0 |
| Short ones joined to 34 s or more | 8 | 0 | 0 |

The 160 plain windows and 16 long recordings of M1 were no longer on the machine. The last two rows stand in for them.

## Again

```bash
scripts/vf-agent build
scripts/speech-latency.py after        # about 3 minutes; uptime first
cargo test -p vf-stt --test supervisor # the scripted worker
```
