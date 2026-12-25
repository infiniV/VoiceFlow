# Inputs for the v2.0 build

What the build in `docs/v2/BUILD.md` rests on. Reference only: nothing here ships.

| Path | What it is |
|---|---|
| `DECISIONS.md` | The operator's decisions. They override every report. |
| `answers/` | Reports on architecture, design, dictation loop, models, product and shipping. `models.md` is final; its raw results stay outside the repo. |
| `evidence/` | Measurements and scripts behind the reports. Raw web scrapes are left out. |
| `sky/` | The approved look as working HTML, with screenshots in `shots/`. `aurora.js`, the wide ribbon, is approved too. |
| `sounds/` | The approved Orbit cues and the scripts that make them. |

The Sky tools need `PLAYWRIGHT_DIR` set to an installed `playwright` package. Paths such as `/data/voiceflow-v2` are on the
operator's laptop.
