<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/logo-dark.png">
    <img src="media/logo-light.png" alt="VoiceFlow" width="320">
  </picture>
</h1>

<h3 align="center">Hold a key and talk. Let go, and your words are written where your cursor is.</h3>

<p align="center">
  Free and open source. Your voice stays on your computer. No account.
</p>

<p align="center">
  <a href="https://github.com/infiniV/VoiceFlow/releases"><b>Download</b></a> for Linux, Windows and macOS (experimental)
  &nbsp;·&nbsp; <a href="#install">Install</a>
  &nbsp;·&nbsp; <a href="#does-it-run-on-my-system">Systems</a>
  &nbsp;·&nbsp; <a href="#privacy">Privacy</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="media/demo-still-dark.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="media/demo-still-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="media/demo-dark.webp">
    <img src="media/demo-light.webp" alt="Ctrl and Super are held down, the spoken words run through a small pill of northern lights, the keys are let go, and the sentence stands in a note" width="100%">
  </picture>
</p>

It writes into the window you are in: a chat, a mail, an editor, a terminal with a coding agent. The pill at the edge of the
screen shows that it hears you, with the last few words you said.

<p align="center">
  <a href="https://infiniv.github.io/VoiceFlow/#film"><img src="media/film.webp" alt="Play the film: Say the whole prompt out loud. A blue ball with a surprised face sits between the words" width="70%"></a>
  <br><a href="https://infiniv.github.io/VoiceFlow/#film">VoiceFlow in 25 seconds, with sound</a>
</p>

## What it does

### Long prompts, kept in full

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/dictation-dark.webp">
    <img src="media/dictation-light.webp" alt="The Dictation page: the last dictation in full, with a time beside each paragraph" width="100%">
  </picture>
</p>

- **Hold** Ctrl+Super (Ctrl+Win on Windows, Ctrl+Cmd on a Mac), talk, let go. **Or tap** it, talk with your hands free, and tap
  again. You can pick another key in Settings.
- **Nothing you said is lost.** Each dictation is written to the disk while you talk. If a paste did not work, the text is on the
  clipboard. After a crash or a lost microphone, it is on the Dictation page.
- **Say a file name** from your project while you talk to a terminal on Hyprland or X11, and it is written the way the project
  spells it.

### It learns your words, and asks first

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/words-dark.webp">
    <img src="media/words-light.webp" alt="The Words page asks: Is this right? You changed para keet to Parakeet. Yes, use it, or No" width="100%">
  </picture>
</p>

Fix a word on the Dictation page, and VoiceFlow asks if it should always write it that way. It changes nothing without your yes.

### Meetings, written down

<table>
  <tr>
    <td width="50%">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/meeting-dark.webp">
    <img src="media/meeting-light.webp" alt="Recording a meeting: a clock, and one band of light for you and one for everyone else" width="100%">
  </picture>
    </td>
    <td width="50%">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="media/transcript-dark.webp">
    <img src="media/transcript-light.webp" alt="A finished meeting: the recording, a short summary with decisions and action items, and what was said" width="100%">
  </picture>
    </td>
  </tr>
</table>

VoiceFlow records your microphone and the sound of the call apart, so the transcript says who was you. If you connect an AI
service, it can also write a summary.

### Speech models that run on your computer

The first model is a 528 MB download and knows 14 languages. Another one knows 100. They run on the processor, or on the graphics
chip through Vulkan or Metal. "Speech model" in Settings shows them all.

All text in these pictures is made up.

## Install

Get the file for your system from the [releases page](https://github.com/infiniV/VoiceFlow/releases).

| System | File | What to do |
|---|---|---|
| **Windows** 10 and 11 | `-setup.exe` | Start it. It needs no administrator |
| **Debian** 12 or newer, **Ubuntu** 24.04 or newer | `.deb` | `sudo apt install ./voiceflow*.deb` |
| **Fedora** | `.rpm` | `sudo dnf install ./voiceflow*.rpm` |
| **Other Linux** | `.AppImage` | `chmod +x voiceflow*.AppImage`, then start it |
| **macOS** 14.6 or newer, experimental | `.dmg`, `aarch64` for Apple silicon, `x86_64` for Intel | Drag VoiceFlow to Applications, then see below |

The first start has three short steps. You see your microphone move and dictate a sentence, while the speech model downloads.

**Windows warns that it protected your PC?** The installer is not signed yet. Choose **More info**, then **Run anyway**. Where
Smart App Control is on, Windows may refuse to start it.

**macOS refuses to open it?** VoiceFlow has no Apple certificate yet, so you allow it once:

1. Open VoiceFlow and close the warning.
2. Open System Settings, Privacy & Security, and scroll down to Security.
3. Press **Open Anyway** next to VoiceFlow, and confirm.

After an update macOS may ask for the Accessibility permission again.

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

## Does it run on my system?

| System | State | What to know |
|---|---|---|
| Linux, Hyprland | **Works** | On 0.56 the key works without setup. From 0.57 Ctrl+Super needs lines in your Hyprland settings, a key like F9 does not |
| Windows 10 and 11, 64-bit | **Works** | It can't paste into a window that runs as administrator; it copies the text instead |
| macOS 14.6 or newer | **Experimental** | The key, the paste and the pill passed tests on macOS 15 and 26. Nobody uses it daily yet. Intel Macs do not use the graphics chip |
| Linux, Sway | Tests only | You add two lines to the Sway settings for the key |
| Linux, niri | Tests only | You add a line for the key and pick a single one like F9. Tap only, no holding |
| Linux, GNOME on Wayland | Tests only | Ctrl+Super is not possible, pick a key like F9. No pill. The tray icon needs an extension |
| Linux, KDE on Wayland | Tests only | Ctrl+Super is not possible, pick a key like F9 |
| Linux, X11 | Tests only | No pill |
| Linux on ARM, Windows on ARM, Flatpak | Not supported | |

**Tests only** means that automatic tests with a stand-in for the desktop pass, and nobody has used it there yet. If you do, please
[say how it went](https://github.com/infiniV/VoiceFlow/issues). "This computer" in Settings shows what works on yours, and what to
do about the rest.

## Privacy

Your voice is turned into text on your computer, and no recording is ever sent anywhere. VoiceFlow has no telemetry. It connects
to the internet for these things only:

| When | Where to | What is sent |
|---|---|---|
| You download a speech model | huggingface.co, or hf-mirror.com if that fails | Nothing about you or your text |
| You turned on "Rewrite with AI" (off at first) | The service you picked, or a program on your computer such as Ollama | The text of the dictation, the name of the app you talk to, your learned words, your instruction and your key for the service |
| You press "Summarize" on a meeting | The same | The transcript and your key |
| Once a day it looks for a new version of itself. You can turn this off in Settings | GitHub | Which version you have. Like every site, GitHub sees your internet address |

- Every new dictation says whether its text stayed on this computer or which service got it.
- "Stay offline" in Settings stops all of it, also an AI service on your own computer such as Ollama. Dictation works as before.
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
