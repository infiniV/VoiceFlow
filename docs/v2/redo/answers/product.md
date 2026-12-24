# Product, and whether our research is true
Checked 2026-12-24 against `v2-next` at 7b271b0. Labels: **measured** (I ran it or read the code), **sourced** (link), **guess**. Evidence and scripts are in `product/`. Reddit blocked automated reads, so there are no Reddit counts here. I did not run the app.

## Verdict, ranked by what a user would feel
1. **We lose dictations silently, and that is the one unforgivable bug in this category.** An empty result goes straight to Idle with no message, row or audio (`crates/vf-core/src/dictation.rs:174`). Our default model has an open report of exactly this: Cohere 2 Nano Q8 "intermittently returns empty transcript" on valid 4–34 s speech, on CPU and Vulkan ([Handy #2648](https://github.com/cjpais/Handy/issues/2648), open since 2026-12-08). That fits the operator's two vanished recordings. It is a lead, not a proven cause; our own voice-activity gate (`crates/vf-stt/src/worker.rs:167`) is the other suspect.
2. **Our default text rules corrupt normal speech, and developers' speech most.** Measured: "Remove the trailing comma in package.json" becomes "Remove the trailing, in package.json". "The trial period ends" becomes "The trial. Ends". "A 5 mm drill" becomes "a 5 drill".
3. **The learning loop makes the app worse.** One edit creates a global replacement that is active at once. Correct "red" to "read" once and "Make the button red" becomes "Make the button read" everywhere (measured).
4. **Our differentiators have expired.** Three open-source rivals already learn from corrections. Wispr Flow and Superwhisper both ship on Linux, and Superwhisper is the default dictation on Omarchy 4.5, the distribution this machine runs.
5. **The open ground is long prompts to coding agents, done locally:** nothing lost, readable in the agent's prompt, and spelled the way the repo spells it. I found no shipping app that does all three on-device in a terminal.

## 1. Who it is for, and the sentence
**For:** people who talk to coding agents for minutes at a time, across terminals and editors, on Linux first and then Windows and macOS, and who won't send voice or code to a vendor. The operator is this user. General dictation comes free with it; the reverse is not true.

**The sentence:** *Talk to your agents for as long as you like. Every word lands, spelled the way your repo spells it, and none of it leaves your machine.*

We cannot say it honestly today. "Every word lands" fails (verdict 1), and "the way your repo spells it" does not exist yet.

**What people complain about.** Counts are keyword matches over 513 App Store reviews of 3 stars or fewer (6 countries, most recent first) and 3,848 issue titles, and themes overlap. App Store reviews are of the phone apps, so read them for loss, price and privacy, not desktop behaviour. For the issue columns I read 20 random hits per theme: about 15 of 20 hotkey hits and 17 of 20 paste hits were on theme.

| Theme | Wispr (329) | Superwhisper (127) | Willow + Aqua (57) | Issues: Handy, VoiceInk, OpenWhispr, FluidVoice (3,848) |
|---|---|---|---|---|
| Price, paywall, cancelling | 32 | 30 | 7 | 13 |
| Crash, freeze, CPU, RAM | 10 | 14 | 3 | 197 |
| Hotkey dead or stuck | 4 | 2 | 1 | 128 |
| Paste did not land, or wrong text | 2 | 5 | 0 | 94 |
| **Speech lost, empty or clipped (hand-checked)** | 7 | 14 | 0 | 27 |
| Slow | 17 | 9 | 4 | 65 |
| Mic or Bluetooth | 5 | 1 | 1 | 69 |
| Privacy, forced account, cloud | 15 | 7 | 6 | 23 |

- **Loss** is rarer than hotkey trouble but angrier: "especially annoying with long input - you lose whole conversations!" (Superwhisper, 2 stars, 2026-02-16). ChatGPT has the same wound: "Roughly 20%–30% of the time, my entire input is lost" ([OpenAI forum](https://community.openai.com/t/long-voice-inputs-keep-disappearing-we-need-real-safeguards-for-dictation/1335049), 2025-08; [again](https://community.openai.com/t/intermittent-dictation-failures-lost-recordings-and-no-recovery-options/1417662), 2026-11).
- **Price** is the top theme for paid apps, and a free app wins it outright.
- **Paste:** the most-discussed Handy issue is "Pastes clipboard instead of spoken text" ([#502](https://github.com/cjpais/Handy/issues/502), 94 comments, still open).
- **Privacy:** "It has no way to enforce offline usage" (Superwhisper, 1 star, 2026-09-28).
- **Built-in dictation:** Windows voice typing needs the internet ([Microsoft](https://support.microsoft.com/en-us/windows/use-voice-typing-to-talk-instead-of-type-on-your-pc-fec94565-c4bd-329d-e59a-af033fa5689f)). macOS stops after 30 s of silence ([Apple](https://support.apple.com/guide/mac-help/use-dictation-mh40584/mac)), which is fatal when you pause to think. I have no counts for either.

**What people love** (1,116 Wispr reviews of 4–5 stars with real text): speed 33%, accuracy 29%, cleanup and formatting 12%, accents and languages 5%, any app 5%, AI prompts 5%, learning my words 3%. Learning is retention, not the reason anyone switches.

**Would change my mind:** desktop interviews or Reddit data showing most switchers do not use agents.

## 2. Research audit: 25 claims re-checked today

| # | Claim (file) | Finding | Decision affected |
|---|---|---|---|
| 1 | VoiceInk does not learn (07 matrix) | **Wrong.** `AutoLearnService.swift` exists since 2026-09-12 | "Learns" as differentiator |
| 2 | OpenWhispr, FluidVoice learning "?" (07) | **Wrong by omission.** Both ship it; OpenWhispr's is on by default. Weak on Linux, Electron and terminals ([#3133](https://github.com/OpenWhispr/openwhispr/issues/3133), [Fluid #1032](https://github.com/altic-dev/FluidVoice/issues/1032)) | Same. Where it fails is our opening |
| 3 | Superwhisper on Linux: "reports conflict" (07) | **Stale.** [Ships on Linux](https://superwhisper.com/docs/get-started/introduction.md); [default on Omarchy 4.5](https://omarchy.org/news/2026/11/omarchy-4-5/) | Linux positioning |
| 4 | Wispr came to Linux 2026-12-16 (07) | True but undersold: [names Omarchy, detects Claude Code and Codex, splits long pastes](https://wisprflow.ai/post/flow-on-linux) | Agent features moved out of scope |
| 5 | Wispr sends a screenshot by default (07 §2, §3a, §5) | **Wrong now.** Text context is on by default; [screenshots are a separate option, off](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness) | Any privacy comparison we publish |
| 6 | Our edit rate is Wispr's "Dictation Edit Rate" (07 §3e) | **Wrong.** Theirs is the [share of dictations people edit](https://wisprflow.ai/canto-1-results); ours is word distance | The "getting better" card |
| 7 | Rules are always on, free and safe (07 §4, §7) | **Never supported.** Latency was tested, meaning was not. See verdict 2 | Rules default on |
| 8 | Promote a rule after one confirmed edit (07 §3d) | **Never supported**, and harmful as built | Learning loop |
| 9 | STT vocabulary biasing is must-have no. 2 (07 §6) | Not delivered: the default model has `vocabulary: false` in `catalog.json`, so learned words never reach it | Default model |
| 10 | Parakeet boosting: +3.0, ignored when streaming (07 §3c) | True ([docs](https://github.com/handy-computer/transcribe.cpp/blob/main/docs/prompting.md)) | Model choice |
| 11 | S1-mini needs a GPU to be fast enough (07 §3, §4) | Unsupported: its card says it "runs comfortably on a laptop CPU"; we never timed it | Local cleanup deferred |
| 12 | Handy is "roughly feature complete" (07) | True ([v0.10.0](https://github.com/cjpais/Handy/releases/tag/v0.10.0)) | Compete on quality, not count |
| 13 | Handy has no learning, no meetings (07) | True in `settings.rs`; ideas #1377, #2310, #2732 are open | Same |
| 14 | Handy has 212 open issues (03, 07) | **Wrong label.** That includes pull requests; 71 are issues | Overstates Handy's weakness |
| 15 | Live overlay is parity with Handy (07) | Half true: Handy's overlay is off by default on Linux because it can steal focus | We undervalued our pill |
| 16 | Handy transcribes files "GUI only" (FEATURES F1) | **Wrong.** It has a `--transcribe-file` CLI ([#2221](https://github.com/cjpais/Handy/issues/2221)) | F1's "beats Handy" claim |
| 17 | Meetings set us apart (07 §5) | Weak demand (11 votes; file transcription has 62), and Wispr, Hex, OpenWhispr and FluidVoice ship them | Meeting investment |
| 18 | evdev needs the `input` group (03, 05) | **Stale.** handy-keys now says not to, and to [ship a udev `uaccess` rule](https://github.com/handy-computer/handy-keys) | Linux hotkey setup |
| 19 | cpal 0.18 "now has" `build_loopback_stream` (03 §4) | **Wrong.** It is under [Unreleased](https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md); 05 has it right | Mac and Windows loopback |
| 20 | macOS 27.3 split Accessibility (05) | True ([Recall.ai](https://www.recall.ai/blog/ax-app-access)) | Copy-only mode is required |
| 21 | Under 27.3, "Choose Apps" plus Input Monitoring is enough (05 §0, §5) | **Contradicted on beta 2:** hotkey and paste both dead with that grant ([VoiceInk #1089](https://github.com/Beingpax/VoiceInk/issues/1089)). Needs a Mac on the release build | macOS onboarding |
| 22 | Azure signing for individuals is US/Canada only (05) | True ([Microsoft](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)) | Release route |
| 23 | Webviews must be created lazily (03 §7) | Evidence true (#2717, #2718 still open), but the code now keeps the overlay alive | Idle RAM |
| 24 | Tauri wins on RAM and startup (03 §5) | Mostly labelled guesses; nothing was benchmarked. Fine as a choice, not as proof | Framework (I would not reopen it) |
| 25 | R3: silence writes no row (01 §2.1) | Copied from v1 behaviour, not from users. It hides every failed decode | Silent loss |

The pattern: competitor facts were read from READMEs, and v1 behaviour was promoted to a requirement. LOG.md repeats it: "VERIFIED" often meant a fake or a path that skips the hotkey, so p50 was 175 ms on paper and about 2,180 ms for the operator.

## 3. Are we better than Handy?
**No, not today.** We have more features. Handy has the better core, and the core is the product.

| | Handy 0.10.3 | VoiceFlow v2 now | Better |
|---|---|---|---|
| A failed dictation | Keeps recent audio (5 by default), retry from history | Nothing kept, nothing said | **Handy** |
| Correct target text | Known clipboard race, 500 ms restore delay on Linux | About 2.2 s to deliver; one wrong-text report | **Handy** |
| Activation | Hold or tap on one key, by default | Separate hold and toggle keys | **Handy** |
| Default text rules | Filler removal only | Filler removal plus rules that corrupt text | **Handy** |
| Custom words | Reach the model when it supports them | Not used by our default model | **Handy** |
| Install and platforms | Signed Windows, notarized macOS, updater (signing per research 05, not re-checked) | Linux build; no updater endpoint; Mac and Windows never run | **Handy** |
| Mic when idle | Closed by default | Open all session (`capture.rs`, CONTRACTS §3.6) | **Handy** on trust, us on first word |
| Linux pill | Off by default | Layer-shell, on by default | **Us** |
| Keys and API secrets | Settings file | OS keyring | **Us** |
| Per-app behaviour | Shell hook | Built in | **Us** |
| Meetings | None | Works, headless-tested | **Us** |
| Learning | None | Exists, harmful until fixed | Neither |

**An unarguable yes** needs five published results, same machine, same audio, both apps:
1. Zero lost dictations in 1,000, including killed workers and empty decodes.
2. Text in the right window 200 times out of 200, with the real hotkey.
3. Lower release-to-text p50 and p95 than Handy with the same model.
4. Fewer wrong file and symbol names on 100 spoken coding prompts.
5. First successful dictation sooner on a clean Ubuntu, Omarchy and Windows install.

Wispr leads on polish: 79.4% of drafts sendable unedited against 59.8% for Superwhisper on 761 Mac clips ([Dictation Bench report](https://artrealmai.com/article/voice-arena-dictation-bench-wispr-flow-tops-10-apps); neither Handy nor we were tested). We should not claim to beat it on prose.

## 4. Features: keep, hide, cut
Need is from votes, issues and reviews. Lines are non-generated source. The app has about 31,900.

| Feature | Need | Works now | Cost | Verdict |
|---|---|---|---|---|
| Hold to dictate, paste | Everyone | Slow, can lose text | Core | **Keep, fix first** |
| Toggle key | Many (long prompts) | Yes | Small | **Keep**, merge into one key: tap locks, hold holds |
| History, search, copy | Most | Yes | Small | **Keep** |
| Keep audio, retry | Everyone, once | Off by default, so useless when needed | 169 | **Keep, on by default** for recent audio |
| Fillers | Most | Eats "mm" and "ER" | Small | **Keep**, unambiguous fillers only |
| Spoken punctuation, "scratch that" | Few; models punctuate already | Corrupts text | Small | **Off by default** |
| Dictionary | Many | No effect on default model | In 1,300 | **Keep** |
| Learning | Some (3% of praise) | Harmful | In 1,300 | **Rework** (section 6) |
| Fix-last | Some | Opens the full dashboard | 167 | **Keep**, as a small box |
| Per-app overrides | Some | Untested live | Small | **Keep**, under Advanced |
| AI cleanup | Many (12% of praise) | Needs a key; never run live | 2,421 for all LLM code | **Keep**, off by default |
| File transcription and CLI | Handy's top request (62) | Yes | 542 | **Keep** |
| **Prompt library** | Handy: 27 and 22 votes | Mock-tested only | 379 | **Cut to one custom instruction** |
| **Command mode** | Handy: 7 votes. Wispr keeps it paid and off by default | Mock-tested; no selection on Mac or Windows | 312 | **Cut.** An agent already does this |
| **Language hold key** | Handy 10 votes, OpenWhispr #233 | Unit-tested | Small | **Hide.** Later: limit auto-detect to your languages |
| **Type mode** | Escape hatch when paste is blocked | Typing breaks elsewhere: Handy [#429](https://github.com/cjpais/Handy/issues/429) (31 reactions), #439 | 381 | **Cut** |
| **Media pause** | 7 votes | Linux only; fake players only | 389 | **Cut** |
| **Meetings** | 11 Handy votes, but v1 here held 46 recordings against 5 dictations | Headless pass | 2,926 (9%) | **Keep as is**, out of onboarding, no new work |
| 10-model picker | Few | Yes | Small | **Show three** (Recommended, Small, More languages) |
| 49 settings | Few | Two help texts are false* | Medium | **About 12 visible**, rest under Advanced |

*"Auto uses Ctrl+Shift+V in terminals": the code sends Shift+Insert (`vf-output/src/lib.rs:114`). "Removes um, uh, you know": "you know" stays.

## 5. Three moments worth showing a friend
**A. "It knew my repo."** Say "look at settings fields dot ts and rename language hold". What lands is `settingsFields.ts` and `language_hold`.
- *Build:* at key-down, find the repo, list files with `git ls-files`, and match spoken names in the transcript. Names go to the model as vocabulary where supported, then through a local matcher.
- *Feasible:* listing took 7 ms on two repos here; 78% and 97% of files have a unique spoken "name dot extension" (measured, `repo-probe.txt`).
- *Hard:* choosing the repo. I found 18 agent processes across 3 repos on this machine, and in an app like T3 Code the window does not reveal which one. Use the terminal's working directory, else recently active repos, else do nothing. 63% of names in our repo are single words like "main", so match only with an extension, "file", or several words.
- *Rivals:* Claude Code's [`/voice`](https://code.claude.com/docs/en/voice-dictation) hints project and branch names, but streams audio to Anthropic and does not work over SSH. Wispr's [variable recognition and file tagging](https://docs.wisprflow.ai/articles/6434410694-use-flow-with-cursor-vs-code-and-other-ides) are listed for Mac and Windows, need a supported editor, and run in its cloud.

**B. "I talked for six minutes, pulled the plug, and lost nothing."** Audio reaches disk as you speak, finished sentences show in the pill, and after a crash the app offers the text back.
- *Agent part:* Claude Code collapses pastes over 800 characters into `[Pasted text #1]`, so you cannot read your own prompt ([OpenWhispr #3602](https://github.com/OpenWhispr/openwhispr/issues/3602), one user's measurement). Paste in parts of about 700 characters. Wispr does this; I found no open-source app that has shipped it.
- *Hard:* several pastes in a row without losing focus, order or the user's clipboard. If focus moves, stop and offer the rest.

**C. "This, and this."** While holding the key, copy an error, a URL or a path. It lands in the prompt at the word where you said "this", as a fenced block.
- *Why:* prompts are speech plus evidence, and today you dictate, stop, paste and dictate again. Handy users asked for it (#933, #916; few votes). Hex pairs speech with screen recording, which is heavier.
- *Hard:* aligning copy time with words when the default model has no word timestamps (place it at the nearest segment break), ignoring password-manager copies, and keeping it clear of our own clipboard restore. Demand is a **guess**: prototype it with the operator before promising it.

## 6. Learning from corrections
**What people expect:** fix a name once and never see it wrong again, with nothing else changing.

**What is broken** (measured, `text-probe.txt`; I chose sentences likely to break it, so this shows harm, not frequency):
- 14 plausible edits created 12 active global rules. 11 of them damaged the next sentence that used the original word properly.
- "Edits per 100 words" averages only dictations the user corrected (`vf-store/src/dictations.rs:240`), so it cannot show improvement.

**What we can observe without being creepy:** fixes made in our own history and fix-last box; repo file names, only when asked for by turning the feature on. Not other apps' text fields. Reading those is unreliable where our users live (claim 2), and it is the behaviour people dislike in Wispr.

**The smallest loop that visibly improves in week one:**
1. Fix-last opens a one-line box over the current app. Click the wrong word and type the right one.
2. If the heard form is not an ordinary word ("superbase"), learn it now. If it is ("red", "cloud"), ask once: *Always*, *Only in this app*, *Just this time*. The default is *Just this time*.
3. Learned names also go to the model as vocabulary, which needs a model that accepts them.
4. The pill marks a learned word when it is used, with undo. Home shows "Fixed for you 14 times this week". That number is true and rises.

**Would change my mind:** a trial where passive learning on Linux terminals gets more than 9 in 10 corrections right.

## 7. Trust
**Promises we can prove:**
- **An offline switch** that blocks every network call in the process, with a test that runs a dictation in a network namespace with no interfaces. The only outbound code today is model download and the optional AI provider (`vf-stt/src/download.rs`, `vf-llm`).
- **A per-dictation line in history:** "Stayed on this machine" or "Text sent to Groq".
- **Open source, reproducible builds, no account, no telemetry.** Necessary but not sufficient, because Handy, Hex and VoiceInk say it too.

**What breaks trust now** (measured by reading the code):
- With AI cleanup on, the full dictated text is written to the log file: `log::info!("phase {phase:?}")` prints `Cleaning { text }` (`runtime.rs:201`). Learned words are logged too.
- The mic is open from launch to quit. "Listens to your microphone all the time" is a real one-star Wispr review (2026-02-23). Close it when idle, and measure what the first word costs. Audio owner decides how.
- "Reset all" leaves dictation audio files, provider rows, API keys and logs (`commands.rs:106`).
- Onboarding says "Everything stays on this machine" without the AI-cleanup exception.

## 8. The first five minutes
**Ideal script** (times for a 50 Mbit/s link; the default model is 528 MB, so about 85 s):
1. **0:00** Install, open. One screen: the sentence, "Works offline after one download", one button. The download has already started.
2. **0:20** Speak. The meter moves. If the mic is silent or virtual, say so and pick a better one.
3. **0:40** Press your key. We register it, detect conflicts, and on Hyprland offer to add the bind with one click and show the change.
4. **1:10** A real text box: "Hold the key and say what you're working on." If the model is still arriving, record now and transcribe when it lands.
5. **1:50** Your words appear. Then: "Now try it in your terminal", and the app reports the first delivery outside itself.
6. **2:30** Done. The window closes and says where it lives.

**What the code does** (`Onboarding.tsx`):
- The download starts only on a click (line 255), and Continue is never disabled (116). You can finish with no model, on a page that says "You're ready to dictate" and labels the untouched model "(downloading)" (90–94).
- There is **no dictation anywhere in onboarding.** The mic step moves a meter; the hotkey step cancels its own recording.
- The first real attempt happens alone, in another app, with the failure modes in verdict 1.
- Hyprland users must paste a snippet by hand, and the default chord is one the page itself warns about.
- All read from the code. I have no timing of a real newcomer.

## Keep / change / delete
- **Keep:** the reducer (pure and well tested; it needs new states, not a rewrite), store and search, file transcription, meetings, the keyring, the Linux pill, the catalog's pinned checksums.
- **Change:** `vf-text/rules.rs` defaults; `vf-text/learn.rs` promotion; `Onboarding.tsx` (rewrite); `settingsFields.ts` (12 visible); `FixLast.tsx` (small box); the learning card; README, which still describes v1.
- **Delete:** `command.rs` and `vf-llm/src/command.rs`, `media.rs`, `linux/typing.rs`, the prompt library UI and Handy import, the language key's settings row.

## Build units
P = can run in parallel once unit 1 lands. Coordinate file ownership with the other areas' specs.

1. **Nothing is ever lost.** Owns `dictation.rs`, `runtime.rs`, `history_audio.rs`, store. Audio on disk while recording; empty, failed or cancelled-by-crash results get a row, a message and Retry. An empty result on audible speech retries on a second model or without the voice gate. *Check:* a fake engine returning "" on speech leaves one history row with audio. Fails today.
2. **Text rules that do no harm (P).** Owns `rules.rs`, `Text` defaults. *Check:* the 13 sentences in `text-probe.rs` keep their meaning at defaults. 10 fail today.
3. **Learning that does no harm (P).** Owns `learn.rs`, `FixLast.tsx`, `Dictionary.tsx`, the metric. *Check:* the 14 edits leave all unrelated sentences unchanged while "superbase" still becomes "Supabase". 11 fail today.
4. **Clean logs, real reset, offline switch (P).** Owns logging, `reset_all`, HTTP clients. *Check:* a dictated canary string never appears in `logs/`; after reset the data dir and keyring hold nothing. Fails today by reading.
5. **Cuts (P).** The delete list above. *Check:* symbols are gone, `scripts/check.sh` passes, old settings files still load.
6. **Agent delivery.** After the delivery fix. Owns the paste pipeline's terminal path. *Check:* 2,000 characters reach a terminal sink as ordered pastes of at most 700, byte-identical. Fails today.
7. **Onboarding with a real dictation.** After 1. Owns `Onboarding.tsx`. *Check:* setup cannot finish without a transcript shown or an explicit skip. Fails today.
8. **Repo names.** After 3. New crate `vf-context`. *Check:* 100 spoken prompts over a fixture repo: at least 90% of names right, zero false replacements. Fails today.
9. **Omarchy backend and the public Handy comparison.** After 1–7. *Check:* the five results in section 3, published with the script.

## v2.0 feature list
**Must**
- Never lose speech: it is the category's worst failure and we have it.
- Correct, fast delivery with the real hotkey: about 2.2 s today makes everything else irrelevant.
- One key, hold or tap: long prompts need hands-free, and Handy already does it.
- Pill with running text and honest failure messages: the only feedback a user gets.
- Harmless text rules: today's defaults damage prompts.
- History with recent audio and Retry: turns a failure into a click.
- Dictionary on a default model that uses it: names are what agents get wrong.
- Long pastes split for terminal agents: the operator's daily use, and Wispr has it.
- Onboarding that ends in a real dictation: otherwise the first failure happens alone.
- Offline switch, clean logs, true reset: makes the privacy promise provable.
- Signed installers with updates: without them, no fix reaches anyone.

**Should**
- Repo file and symbol names: the reason to switch; slips only if unit 8 misses its bar.
- Fix-last box with safe learning: visible improvement in week one.
- AI cleanup with your own provider: 12% of praise, but it needs a key, so never the default.
- File transcription and CLI: built, works, top Handy request.
- Meetings, unchanged: used here, costs little if left alone.
- Per-app paste and cleanup settings: built and small, so Advanced only.
- Omarchy dictation backend: how Linux users now find these apps.

**Later**
- Copy-while-talking (moment C): promising, demand unproven.
- Local cleanup model: time S1-mini on CPU first.
- Auto-detect limited to your languages: better than a second key.
- Speaker names in meetings: only if meetings prove popular.
- Agent replies and approvals by voice: Superwhisper has it on Mac; a second product for us.

**Never**
- Command mode: your agent already edits text.
- Type mode: a bug source, and paste plus copy covers it.
- Media pause: not worth a D-Bus worker.
- Prompt library: one instruction is enough.
- Reading other apps' text fields: costs the trust we sell.
- Accounts, telemetry, streaks: the opposite of the pitch.

## Questions for the operator (defaults apply if unanswered)
1. Position v2.0 on coding agents first? **Default: yes.**
2. Keep recent dictation audio on by default? It is what makes Retry possible. **Default: yes, last 20 or 24 hours, local only, one switch.**
3. Remove command mode, type mode, media pause and the prompt library, all built today? **Default: yes.**
4. Close the mic when idle if the first word survives? **Default: yes.**
