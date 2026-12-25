# Speech quality (M1)

Measured 2026-12-24 on 8 shared CPU cores with 3 threads, no GPU. Times on that machine say nothing about the laptop, so
none are given; the cost is audio seconds decoded.

- Model: `cohere-transcribe-2.0-nano-Q8_0.gguf`, sha256 `2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89`.
  Voice gate: `silero-vad-v6.2-F32.gguf`. Language Auto, style verbatim, no vocabulary.
- Clips: `bench/stt/fixtures.py`, public datasets pinned to a revision. Core means every second or third clip of the big sets.
- "Old" is the worker before M1. "New" drives the shipped `vf_stt::worker::Dictation`.
- Brackets are 95% intervals from resampling clips, paired. A false sentence end is a `.`, `?` or `!` where the speaker's
  text has none, per 1,000 words.
- Only this model was measured. Nothing here compares it with another.

## Old against new, same clips

| Set | Clips | WER old | WER new | Change | False ends old | new | Change |
|---|---|---|---|---|---|---|---|
| dictation | 37 | 5.36 | 4.03 | -1.33 [-2.37, -0.51] | 38.0 | 13.7 | -24.3 [-33.3, -17.1] |
| dictation, fan | 17 | 4.02 | 1.96 | -2.06 [-3.22, -0.89] | 46.8 | 10.8 | -36.0 [-46.6, -25.0] |
| dictation, noise at 5 dB | 20 | 15.58 | 9.69 | -5.89 [-9.46, -2.41] | 32.8 | 10.9 | -21.8 [-30.5, -14.5] |
| technical | 24 | 13.47 | 9.62 | -3.86 [-5.63, -2.27] | 32.6 | 7.6 | -25.0 [-32.5, -18.0] |
| whispered | 16 | 32.77 | 6.04 | -26.72 [-39.54, -17.25] | 61.4 | 14.3 | -47.1 [-71.0, -20.7] |
| disfluent | 75 | 2.35 | 2.41 | +0.06 [-0.41, +0.59] | 20.1 | 11.3 | -8.8 [-14.0, -3.7] |
| **the six above** | 189 | 11.01 | 6.05 | -4.96 [-6.64, -3.24] | 36.1 | 11.6 | -24.5 [-28.6, -20.5] |
| accents | 100 | 10.38 | 9.00 | -1.38 [-2.01, -0.76] | | | no punctuation in the source |
| Indian English | 75 | 3.78 | 3.44 | -0.34 [-0.82, +0.17] | | | no punctuation in the source |

WER does not separate on disfluent and Indian English.

## Whispers

160 windows of 3 to 15 s cut from the 16 whispered dictations, the same clips as on the laptop.

| | Empty | Words written |
|---|---|---|
| Old | 31 | 1,911 |
| Model alone | 0 | 2,943 |
| New | **0** | 2,943 |

240 one to few word whispers cut from the same dictations: the no-voice rule below leaves text on 226 of the 237 the model
alone had. WER 72.90 to 72.73, change -0.17 [-1.05, +0.48]. The dropped ones are single-word fragments; "to" and "that" were
right. So a whisper of one short word can still be lost.

## Nobody speaks

What the model writes with no gate at all, and what the new worker lets through.

| Clips | Count | Model alone | Old | New |
|---|---|---|---|---|
| hush: silence, noise, music, nonverbal (seconds to minutes) | 750 | 1, and 3 more loop until cut off | 1 | 3 |
| hush: speech with other sound, clips with text | 200 | 198 | 196 | 198 |
| Taps, 0.1 to 2.5 s, the rule was tuned on these | 537 | 133 (25%) | not run | 1 |
| Taps held out: music, and other parts of the other sounds | 750 | 174 (23%) | not run | **6 (0.8%)** |
| Pieces of 2.5 to 8 s, tuned on these | 300 | 7 | not run | 0 |

On those 200, WER is 9.65 old, 8.18 new, change -1.47 [-3.63, +0.40]: not separated.

The 3 the new worker lets through: generated silence with one click in it (11 s and 20 s), where the model loops and also
finds words in the second look, and 28 s of footsteps ("Superhuman."). The old worker had 1, a different clip ("はあ。").

Long silence is nearly safe. A short tap is not: the model answers "Okay." or "Yeah." to a quarter of them.

**The rule.** Where the gate hears no voice, decode anyway. If words come back, decode once more with silence after the audio
(3 s, or up to 6 s in total). Words that vanish were invented and are dropped. 3 s alone left 20 of 133; 6 s in total left 1.
In the 6 held-out ones the gate itself heard a voice (peak 0.55 to 0.98), so the rule did not run: 4 are human sounds such as
laughing, 1 is noise, 1 is music.

## A voice and no words

Measured 2026-12-25 on the processor, model and voice gate as above. A take of 8.45 s with the same two short words said twice came
back empty on the laptop, on its processor and its graphics card. The same shape made from public clips does the same here.

**How often.** 5,142 takes from `bench/stt/quiet.py`: one to three words cut out of public dictations and accents, said once,
said twice, or followed by other words, with 0.1 to 4 s of quiet before, between and after. Fillers such as "uh" are left out.

| Takes | No words |
|---|---|
| all | 142 of 5,142 (2.8%) |
| one word / two / three | 9.1% / 2.2% / 2.2% |
| said once / twice / followed by other words | 1.4% / 5.3% / 0 of 1,110 |
| a voice in 10 to 20% of the take / 20 to 30% / 30 to 40% / more | 6.9% / 3.4% / 1.0% / 0.5% |
| like the laptop's: one or two words, twice, 1 s or more before and 2 s or more after | 39 of 374 (10.4%) |
| shorter than 2.5 s | 0 of 121 |

**Why.** The model has an answer for "nobody speaks", and gives it here. It does not end at its first token: in 70 of 70
empty takes the first token is a lone space and the second ends the text. In 129 takes with text that starts with a letter
it never is. In 51 of the 70 the right word starts among the next three tokens in the same scores: it was heard.

- It is the quiet. 30 phrases with 0.1 to 3 s of it on each side, 1,500 clips: no empty one with 0.5 s before and 0.1 s
  after, up to 7 of 18 phrases with 2 s before and 3 s after. Before or after makes no difference. 12 of the phrases never fail.
- The smaller model file (Q4) fails as often: 12.0% of the clips with the other 18 phrases, against 13.1%.
- A part of it is how the library levels the sound, over the whole clip with its quiet. With the level of the short clip 17 of 80 empty
  ones get text, and with that of the long clip 30 of 80 short ones lose it. The other part is the model itself. The level is
  how the model was trained, so it stays.
- It is on a knife's edge: a change in volume of 0.003% gave 6 of 142 takes their text back. So one take says little.
- The prompt is not it: the other style finds 1 of 112, English instead of Auto 65%.

**A part of a text can be lost too.** Not inside one decode: 0 of 3,213 takes with two parts, and 0 of 361 whole clips
with a short phrase before or after. But a take over 28 s is cut at its pauses, and there the last words after a long
pause can be a segment of their own. In 3 of 144 such takes they were missing, and nothing said so.

**What finds the words.** The 112 empty takes of the second run. "Wrong" is mostly the word cut out of its sentence:
where the first decode finds text for the same phrases, 32% of it is wrong too.

| Second look | Words back | Right | Close | Wrong | Time, median |
|---|---|---|---|---|---|
| 1 s of silence after it | 23% | 12% | 5% | 6% | 379 ms |
| 3 s of silence after it | 25% | 15% | 6% | 4% | 465 ms |
| the quiet at the start cut off | 73% | 33% | 14% | 26% | 284 ms |
| the quiet at both ends cut off | 97% | 38% | 23% | 36% | 193 ms |
| all parts in one decode, without the quiet | 97% | 36% | 16% | 46% | 128 ms |
| **each part alone** | **100%** | 46% | 11% | 43% | 167 ms |

The laptop's take got its text back with 1, 2, 3 and 4 s of silence, 12 times of 12. That is luck: of 142 empty takes 34 do
with 1 s and 51 with any of the four.

**Noise.** Of 2,237 clips without a word the voice gate hears a voice in 108 where the model writes nothing. Each part
alone makes words out of 99 of them ("Oh.", "うん。"). Three things tell them from words:

- At least 300 ms of voice in the part. The empty takes have 352 ms or more, half of the noises 64 or less.
- The words must be there with 0.5 s of silence after the part. That is the only decode, so a part costs one.
- The take has 2.5 s or more. No shorter one was ever empty, and a short tap is where the model invents most.

| | Before | With the second look |
|---|---|---|
| Empty takes the rule was made on | 142 | **0** |
| Other takes, from speakers and clips not used before, 1,600 | 27 (1.7%) | **1 (0.06%)** |
| Last words of a long take missing, of 144 | 3 | **0** |
| hush, taps, taps held out: clips with words, of 2,237 | 208 | 210 |
| The same sounds cut elsewhere, half of them 8 dB louder: made-up words, of 3,310 | | 2 ("Whew.", a laugh) |

The 2 new clips with words are "All prisoners in jail are removed..." and "But you could bring them there.": somebody does say that in
those two clips. No other text of the 2,237 changed.

Texts that were there before stay byte for byte the same with the same number of decodes: 1,573 of the fresh takes, 100 whole
clips with a pause and a short phrase, 208 quiet clips and 916 clips of the speech sets (dictation, whispers, accents, noise).

**Time.** On the idle machine, processor only, 49 empty takes of 7 s: the first decode takes 94 ms, the second look adds 58 ms
(median; 95% within 89 ms), for two parts mostly. The table above was timed with four runs side by side, so its times only compare with each
other. 60 takes with text take 148 ms against 146 before, within the noise. A second look ends after 3 s at the latest, and at
once on a cancel or when the next take starts.

**Limits.** A part with less than 300 ms of voice stays empty, so a lone "no" said very fast can still be lost. Then the pill
and history say that a voice was heard and not understood, and the recording is kept. Words that come back are as often wrong
as any single word without its sentence.

## Where to cut

Pause that ends a segment / shortest segment. "Whole" means a take is not cut until it is longer than one decode (28 s).
189 clips, 85 of them over 28 s, 32 of 10 to 28 s.

| Setting | WER | False ends | Decoded after release, s: mean | p50 | p95 | max |
|---|---|---|---|---|---|---|
| Old: 300 ms / 1 s | 11.01 | 36.1 | 1.0 | 0.0 | 2.1 | 28.0 |
| 500 / 4 | 6.64 | 18.9 | 6.8 | 5.1 | 20.7 | 50.5 |
| 700 / 4 | 6.43 | 14.0 | 8.5 | 6.2 | 23.9 | 50.5 |
| 700 / 8 | 6.22 | 12.6 | 9.1 | 6.9 | 23.9 | 45.8 |
| 700 / 12 | 5.88 | 11.4 | 9.7 | 7.4 | 23.7 | 50.5 |
| 1000 / 4 | 5.95 | 12.0 | 10.3 | 7.3 | 25.3 | 50.5 |
| 1000 / 8 | 5.84 | 11.4 | 10.8 | 7.7 | 25.3 | 45.8 |
| Whole, 700 / 4 | 6.15 | 12.1 | 10.0 | 7.0 | 25.4 | 50.5 |
| **Whole, 700 / 8 (shipped)** | 6.05 | 11.6 | 10.4 | 7.3 | 25.4 | 50.5 |
| Whole, 700 / 12 | 5.90 | 10.8 | 10.9 | 8.0 | 25.4 | 50.5 |

The old row is audio after the last cut, from its cut times; the others are counted at the decoder. Over 28 s means the audio
was decoded twice, once with silence after it, because the gate heard nobody in it. The new worker decodes 1.04 times the audio in total.

The rows without "whole" were run before the no-voice rule had its last change (6 s in total, not 3). The three "whole" rows
have the final rule. The shipped one was run both ways and its scores are the same.

Why this one:

- **Takes of 28 s or less stay whole.** On the 32 of 10 to 28 s, false ends fall from 12.6 (700 / 12) to 8.9, change
  -3.7 [-7.0, -0.8]; against 700 / 8 it is -7.4 [-12.7, -2.7]. WER does not separate. The price is work after release: 19.3 s
  of audio on average against 12.4 for 700 / 8 and 2.1 for the old worker.
- **Longer takes: 8 s.** 4 s is worse (WER +0.13 [+0.04, +0.24] on the 85 long clips). 12 s is not measurably better (WER -0.19
  [-0.52, +0.06], false ends -1.0 [-2.2, +0.3]) and leaves more to decode, 11.6 s against 10.4. So the cheaper one.
- The model itself, given a whole take of 10 to 28 s, still ends 8.9 false sentences per 1,000 words. No cut setting goes below that.
- Three settings without "whole" score as well over all 189 clips and do less after release. If the laptop is too slow,
  `whole: false` with 700 / 12 is the one to take.

Several settings were compared on the same clips, so an interval that only just misses zero is weak evidence.

## Learning

293 clips in order, each corrected to its reference with a yes to every suggestion, and the rules so far applied to the
next clip: without the everyday-word gate 3 clips got
better and 53 worse; with it 2 better and **0 worse** (636 rules down to 109). The report's cases suggest nothing
(`everyday_words_are_never_suggested`). List: SCOWL 2020.12.07 up to size 50, 69,211 words, licence beside it in
`crates/vf-text/words/`.

## Again

```bash
W=<work dir>; uv run --with pyarrow --with soundfile --with soxr --with numpy bench/stt/fixtures.py $W
cargo build --release -p vf-bench && export VF_BENCH=$PWD/target/release/vf-bench
bench/stt/bench.py run $W cohere-transcribe-2.0-nano-Q8_0 compute=cpu policy=worker
bench/stt/bench.py run $W cohere-transcribe-2.0-nano-Q8_0 compute=cpu policy=worker,whole=0,pause=700,min=12000
bench/stt/bench.py pair $W <run A> <run B>
```
