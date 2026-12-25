# VoiceFlow design: Sky

The window is sky with soft light in it, and the words sit straight on top. No cards, no icons, no
panels. People open it to find something they said, fix a word or change a setting, then go back to
the app they were writing in. The approved pictures are in `docs/v2/redo/sky/shots`.

## Files

| File | Holds |
|---|---|
| `styles/tokens.css` | Every colour, type size, space and time. Change a value here and nowhere else |
| `styles/app.css` | The component classes. Tailwind's own colours, sizes and radii are switched off, so only tokens work |
| `styles/fonts.css` | Jost 500 and 600, bundled (licence in `public/licenses/Jost-OFL.txt`) |
| `lib/aurora.ts` | The light. Pages reach it through `<Light scene="..."/>` |
| `dashboard/components/ui.tsx` | Shared controls |

## Colour

- Text is `--ink`; second-rank text is `--ink-2`. There is no third grey.
- Buttons are ink on sky: black in light, white in dark. One `main` button per screen.
- `--blue` is for links and the focus ring. `--alert` is for failures and for deleting. Nothing else
  has a colour; the rest of the colour on screen is the light.
- `styles/contrast.test.ts` fails under 4.5:1 for text and 3:1 for control edges, in both themes,
  including every pixel of light that text can sit on. A new colour needs a pair in that test.

## Type

Jost everywhere, weight 500, 600 for emphasis. Nothing under 15 px. Use the `font` tokens through
the classes: `.hero` (60), `h1` (28), `.take-text` (27), `h2` and `.head` (19), `.read` (18), body
(17), `.small` (15). `.num` gives figures one width. `.code` is only for commands, paths and model
ids. The pill uses it too.

## Layout

- Four pages along the top: Dictation, Meetings, Words, Settings. A page inside another links back
  to it by name.
- `.shell` holds `.top` and `.page`. Text aligns to one left edge. Lists are `.rows` with a hairline
  between them. Space comes from `--s1` to `--s7`.
- The window draws at 115%, so its smallest size, 820 by 560, gives the page 713 by 487, and
  everything still has to fit without scrolling sideways.

- The latest take leads the Dictation page, open and in full. One without text says what happened and what still works;
  the sentences are in `dashboard/takes.ts`, one for every `Outcome`.

## Controls

- Actions are words, never icons: `Button` for the main thing, `Action` for the rest.
  `lucide-react` is banned by ESLint.
- Row actions fade in on hover and on focus. They are always there for the keyboard and for
  screen readers.
- A setting is an `Option`: name and one line of help on the left, control on the right.
  What needs the full width goes `below` it. Settings shows the ones people change; the rest are in "Rarely
  needed" or decided by the app. `settingsFields.ts` says which, for every field there is.
- Focus is a 2 px ring that nothing hides.

## Light and motion

- In a meeting the light is a control: two strips while it records, and a slider over the whole recording to press.
  `routes/meetings/Strip.tsx` draws both. Its shape is who talks when, from the transcript. Never bars or a waveform.
- A bright scene never lies behind text. Words and Settings use a dim one, which does.
- Changes take `--fast` or `--move`. Nothing moves unless something is happening.
- The light moves only while VoiceFlow hears the microphone, and comes to rest after it. Behind text it never moves, but
  for the words in the pill: there it is dim, and the words keep 4.5:1 over the loudest voice.
- Loudness makes the ribbon wider and brighter, smoothed. Never bars, rays or a waveform.
- With reduced motion, from the system or from Settings, nothing moves at all.

## Words

Short, plain sentences. Say what happened and what to do next. Name things as the user does:
"This computer", not "System diagnostics". No filler, no exclamation marks, no made-up data.

## The pill

`src/overlay` draws what `app/src-tauri/src/pill.rs` decides. The page has no timers for an outcome, and asks
`pill_state` when it loads. It is always dark, so it reads the same on any desktop.

- Every state is a different picture without its colour. `scripts/pill-check.mjs` compares them in greyscale, and also
  checks words, size, contrast and stillness.
- The last few words show while the user talks, as a sign that they are heard and not as a text to read. New ones come up
  whole behind the others, in the room kept at the end of the line. Then the line moves back into the light, where the
  oldest fade. The words move in the frames of the light and in no others.
- The pill grows once, when the first words come, and keeps that width. Words take the place of "Tap F9 to finish", which
  is back when no new ones came for 4 seconds.
- With reduced motion no word moves: they fill the line, and a full line starts again.
- Other words only when there is something to do or to know.
- See one with `VITE_MOCK=1 pnpm dev` and `overlay.html?pill=<name>`. The names are in `src/mock/pill.ts`.
