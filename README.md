<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.png">
    <img src="media/logo-light.png" alt="VoiceFlow" width="320">
  </picture>
</h1>

<p align="center">Hold a key and talk. Let go, and your words are written where your cursor is.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/dictation-dark.png">
    <img src="media/dictation-light.png" alt="The Dictation page: the last dictation in full, with a time beside each paragraph" width="100%">
  </picture>
</p>

VoiceFlow turns speech into text on your own computer, on Linux, Windows and macOS. It also records meetings and writes them
down. There is no account.

> **2.0 is not released yet.** This page describes 2.0, a new program that replaces version 1. There is no download of it, and
> most systems below have not been tried by a person. You can [build it yourself](CONTRIBUTING.md). The
> [releases page](https://github.com/infiniV/VoiceFlow/releases) has version 1, which looks and works differently.

## How to use it

- **Hold** Ctrl+Super (Ctrl+Win on Windows, Ctrl+Cmd on a Mac), talk, let go. You can pick another key in Settings.
- **Or tap** the key, talk with your hands free, and tap it again.
- **Fix a word** on the Dictation page. VoiceFlow then asks if it should always write it that way. It changes nothing without
  your yes.
- **Say a file name** from your project while you talk to a terminal on Hyprland or X11, and it is written the way the project
  spells it.
- **Record a meeting** on the Meetings page. Your microphone and the sound of the call are kept apart, so the transcript says
  who was you.

If something goes wrong, the text is not lost. A dictation that could not be pasted is on the clipboard, and one that was cut off
by a crash or a lost microphone is on the Dictation page.

VoiceFlow comes with a list of speech models. The first one it offers is a 528 MB download and knows 14 languages. Another knows
100. "Speech model" in Settings shows them all.

## Does it run on my system?

**Tests only** means that automatic tests with a stand-in for the desktop pass, and nobody has used it there yet.

| System | State | What to know |
|---|---|---|
| Linux, Hyprland | Used by a person | On 0.56 the key works without setup. From 0.57 Ctrl+Super needs lines in your Hyprland settings, a key like F9 does not |
| Linux, Sway | Tests only | You add two lines to the Sway settings for the key |
| Linux, niri | Tests only | You add a line for the key and pick a single one like F9. Tap only, no holding |
| Linux, GNOME on Wayland | Tests only | Ctrl+Super is not possible, pick a key like F9. No pill (the small light at the edge of the screen that shows it is listening). The tray icon needs an extension |
| Linux, KDE on Wayland | Tests only | Ctrl+Super is not possible, pick a key like F9 |
| Linux, X11 | Tests only | No pill |
| Windows 10 and 11, 64-bit | **Nobody has started it there** | The code passes a type check, no more: this version was never built into a program or run. It can't paste into a window that runs as administrator; it copies the text instead |
| macOS 14.6 or newer | Beta. **Nobody has started it there** | The code passes a type check, no more, and for Intel Macs not even that was tried. Those do not use the graphics chip |
| Linux on ARM, Windows on ARM, Flatpak | Not supported | |

"This computer" in Settings shows what works on yours, and what to do about the rest.

## Install

When 2.0 is released, its files will be on the [releases page](https://github.com/infiniV/VoiceFlow/releases). Until then,
[CONTRIBUTING.md](CONTRIBUTING.md) says how to build it.

| System | File | Install |
|---|---|---|
| Debian 12 or newer, Ubuntu 24.04 or newer | `.deb` | `sudo apt install ./voiceflow*.deb` |
| Fedora | `.rpm` | `sudo dnf install ./voiceflow*.rpm` |
| Other Linux | `.AppImage` | `chmod +x voiceflow*.AppImage`, then start it |
| Windows | `-setup.exe` | Start it. It needs no administrator |
| macOS | `.dmg` | Drag VoiceFlow to Applications |

The Windows installer is not signed yet. If Windows warns that it protected your PC, choose More info, then Run anyway.
Where Smart App Control is on, Windows may refuse to start it.

Scripts check these packages. The current ones have not been installed on each of these systems yet.

The first start has three short steps. You see your microphone move and dictate a sentence, while the speech model downloads.

### What it asks for

- **Microphone.** macOS asks. Windows has a switch for it in its privacy settings.
- **Linux, GNOME and KDE.** The desktop asks you to agree to the key. The AppImage also asks before it can paste, after you press
  "Allow pasting". Until then the text is copied and you paste it.
- **macOS.** Accessibility, to hear the key and to paste. Without it neither works. "This computer" has a button that opens the page
  with the switch. For meetings also the recording of system audio.

### The keyboard rule of the deb and rpm

GNOME and KDE let no program type into another one. So the deb and the rpm install a rule,
`packaging/linux/70-voiceflow-uinput.rules`, that lets the person signed in at the computer create a virtual keyboard. VoiceFlow
uses it to press the paste keys. The price: **every program you run can then send key presses to any window.** To refuse it:

```bash
sudo ln -s /dev/null /etc/udev/rules.d/70-voiceflow-uinput.rules
```

VoiceFlow then asks the desktop for permission, or copies the text for you to paste.

## Privacy

Your voice is turned into text on your computer, and no recording is ever sent anywhere. VoiceFlow has no telemetry. It connects
to the internet for these things only:

| When | Where to | What is sent |
|---|---|---|
| You download a speech model | huggingface.co, or hf-mirror.com if that fails | Nothing about you or your text |
| You turned on "Rewrite with AI" (off at first) | The service you picked, or a program on your computer such as Ollama | The text of the dictation, the name of the app you talk to, your learned words, your instruction and your key for the service |
| You press "Summarize" on a meeting | The same | The transcript and your key |

- Every new dictation says whether its text stayed on this computer or which service got it.
- "Stay offline" in Settings stops all of it, also an AI service on your own computer such as Ollama. Dictation works as before.
- VoiceFlow does not look for new versions of itself: that part is off until the project has a key to sign them with.
- Recordings of dictations are deleted after a day unless you star them. Dictations stay until you delete them or set a limit
  with "Keep dictations for".
- Keys for AI services are in the keyring of your system, not in a file of VoiceFlow.
- "Erase everything" in Settings deletes dictations, words, meetings, settings and saved keys.

## Report a problem

Open Settings, "This computer", and press "Save a report…". You see all of it before you save it. It has versions, the state of
each check and how long things took. It has nothing you said, and VoiceFlow sends it to nobody. Put it into an
[issue](https://github.com/infiniV/VoiceFlow/issues) and say what you did and what happened.

## More

- [CHANGELOG.md](CHANGELOG.md): what changes for people who use version 1.
- [CONTRIBUTING.md](CONTRIBUTING.md): build it and work on it.
- [docs/architecture.md](docs/architecture.md): how it is put together.

MIT licence, see [LICENSE](LICENSE). The speech models have licences of their own.
