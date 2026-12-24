# VoiceFlow design direction

VoiceFlow is a hold-to-talk dictation tool that runs on the user's machine. People open the
dashboard to find something they said, fix a word it got wrong, or change a setting, then go back
to the app they were dictating into. The UI should feel like a quiet, well-kept notebook of
their own words: fast to scan, nothing competing with the text.

Reading this as: a desktop utility dashboard for people who dictate all day, in a calm, text-first
language, dial ENERGY 1 / RHYTHM 2 / MOTION 1.

## Palette

Carried over from v1 (`docs/v2/research/01-v1-audit.md` §7) so existing users recognise the app.

| Role | Light | Dark | Use |
|---|---|---|---|
| Background | `#fafafa` | `#09090b` | Page |
| Surface | `#ffffff` | `#111113` | Panels, inputs |
| Text | `#09090b` | `#fafafa` | Body and headings |
| Muted | `#71717a` | `#a1a1aa` | Labels, metadata (4.5:1 on background) |
| Line | fg at 10% | white at 6% | Borders and dividers |
| Accent (fill) | `#22c55e` | `#22c55e` | Primary button, switch on, progress fill |
| Accent (ink) | `#15803d` | `#4ade80` | Accent text, links and focus rings. The fill green fails contrast as text on white |
| Recording | `#ef4444` | `#ef4444` | The recording dot only |
| Danger | `#dc2626` | `#f87171` | Destructive actions, failures |
| Warn | amber | amber | Degraded or in-progress states |

Neutrals are zinc. One accent: green means "go / working / learned". It appears on the one
primary action per screen, on a real "on" state and on links. Numbers, logos, badges of a normal
state and decoration are never green. Status that is normal (ok, done) stays muted, so the eye
goes to what needs attention (degraded, failed, waiting).

## Type

- **Display: Jost 500** (OFL, bundled from `@fontsource/jost`). Page titles, onboarding headlines,
  meeting titles and settings section headings only. The VoiceFlow wordmark is a geometric,
  Futura-style sans (round o, pointed v and w); Jost is the OFL face of that family, so the headings
  match the logo. The operator rejected the earlier serif (Newsreader) on sight.
- **Body and UI: Inter 400/500/600.** Kept from v1: it stays legible at 12-15 px and has
  tabular figures for times, counts and the meeting timer.
- **Mono: JetBrains Mono 400.** Only for things the user types or copies verbatim: hotkey chords,
  commands, file paths, model ids. Never for labels or headings.
- Labels are sentence case, 12 px, muted. No uppercase with wide letter-spacing.

## Shape and depth

- Radius: 4 px badges, 6-8 px controls, 12 px panels. The overlay is the only fully rounded
  element (it is the product's pill); switches and progress bars are round because they are
  tracks.
- Panels are flat: surface plus a 1 px line. No background patterns.
- Shadow marks elevation only: toasts (float over content) and the overlay pill (floats over other
  apps). Nothing else casts one.
- Blur: only the overlay pill, so its text stays legible over any desktop content.

## Motion

MOTION 1: hover and focus transitions (150 ms), the 220 ms overlay enter/exit, and a short
enter on toasts and onboarding steps. Indicators move only while work is actually happening
(the overlay aurora while recording or busy, level meters while audio is live). No endless pulse
or ring on any dot: the recording state is already shown by the red dot, the live meter and the
ticking timer. Everything respects `prefers-reduced-motion` and the in-app Reduce motion setting.

**Overlay aurora (operator's choice, Dec 2026).** The pill's meter is a thin ribbon of light,
three tapered strands on a 64 x 16 canvas that drift and widen with the voice level. It is a
moving line, not a glow: no blur, no halo. Its colour (and the dot's) names the phase: red while
recording, blue while transcribing or polishing, green while delivering and on Pasted/Copied;
Failed shows its message with no ribbon. Colours ease between phases over about 260 ms. Frames
run at 30 fps only while the pill is shown and active; the loop stops when it leaves or the page
is hidden. With reduced motion it is one static line whose brightness follows the level.

## Identity motif

The logo's mark, a dot followed by lines of text, is the product: a sound becomes lines you can
read. The UI repeats that idea by keeping dictated text the largest, darkest thing on Home and in
transcripts, with time and metadata set small and muted beside it.

## Icons

lucide-react, 1.75 stroke, kept from v1. Icons appear only on row actions and buttons where the
glyph is the standard one for the action (copy, play, delete, download) and every icon-only
button has a label and tooltip. No decorative icons, no sparkles or lightning.

## Data

The dashboard shows only what the backend returns. Mock data (`src/mock/`) is a development
fixture: its stats and learning numbers are computed from the mock history rows, and it uses no
real people's names.
