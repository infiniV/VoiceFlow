# Changelog

One section per version, newest first, written for people who use VoiceFlow. The release workflow copies the section for the
tag into the GitHub release, which is also where the app sends people who install by hand.

## 2.0.0

VoiceFlow is written anew. It looks different, needs neither Python nor Qt, and brings its own speech engine.

**New**

- **Tap or hold.** One key does both: hold it and talk, or tap it, talk with your hands free, and tap again.
- **Nothing you said is lost.** Each dictation is written to the disk while you talk. After a crash, a pulled microphone or
  a paste that did not work, the text is on the Dictation page. The sound is kept for a day, so you can listen again or try
  again.
- **You see that it hears you.** The last few words appear in the pill while you talk. "Show words while I talk" in Settings
  turns them off, for when you share your screen.
- **It learns, and asks first.** Fix a word and VoiceFlow asks if it should always write it so. Everyday words are never
  touched.
- **New speech models.** The first one is a 528 MB download and knows 14 languages. Whisper is still there for 100
  languages. Speech runs on the processor, or on the graphics chip through Vulkan or Metal.
- **File names from your project.** Say one to a terminal, and it is written the way your project spells it (Hyprland and
  X11).
- **A clean paste.** The clipboard gets its old content back after a paste, and a long text goes into a terminal in parts.
- **More Linux desktops.** Sway, niri, GNOME, KDE and X11 have ways of their own to hear the key and to paste. So far only
  Hyprland was used by a person. The [README](README.md) has the state of each.
- **"This computer"** in Settings shows what works on yours and how to fix the rest.
- **"Stay offline"** stops every connection, also to an AI service on your own computer. Each dictation says whether its
  text left the computer.
- **"Save a report…"** makes a problem report you read before you save it. It has nothing you said in it.
- **deb and rpm packages**, about 35 MB. The AppImage is about 127 MB, that of version 1 was 868 MiB.
- **`voiceflow transcribe FILE`** writes down a sound file from the command line.
- **macOS**, for the first time and experimental: macOS 14.6 or newer, on Apple silicon and Intel. It has no Apple certificate, so
  you allow it by hand the first time. The [README](README.md) says how.

**Gone**

- **CUDA.** The graphics chip is used through Vulkan, which needs no extra download. It has been tried on one NVIDIA card so
  far.
- **The models of faster-whisper.** The new engine reads other files, so you download a model again.
- **The `.tar.gz` for Linux.** deb, rpm and AppImage replace it.

**If you come from version 1**

- 2.0 has a folder of its own and starts empty. Nothing is copied until you press the button: setup offers to copy your
  dictations, meetings, settings and saved keys, and so does "Copy from the older VoiceFlow" in Settings, under "Rarely
  needed". It copies the recordings too, so they need their space twice.
- Version 1 keeps its folder `~/.VoiceFlow`, unchanged. Once you are happy with 2.0 you can delete it yourself.
- Do not run both at once: they would listen for the same key.
- GNOME and KDE: the deb and the rpm install a rule that lets programs you run send key presses. The [README](README.md)
  says why and how to refuse it.

**If you used an early build of 2.0**

- A build from a checkout is now "VoiceFlow Dev", with an empty history of its own. [CONTRIBUTING.md](CONTRIBUTING.md) says
  how that works.
- Editing text by voice, typing instead of pasting, pausing music, the list of saved prompts and
  rules that match loosely are gone. The prompt you had picked stays as your one instruction.
- Keeping recordings for a day is turned on once, and the speech model gives its memory back after 15 idle minutes. You can
  turn the recordings off again.
