hl.config({ misc = { disable_hyprland_logo = true, disable_splash_rendering = true }, animations = { enabled = false } })
hl.bind("CTRL + Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), {})
hl.bind("Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { release = true, ignore_mods = true, non_consuming = true, transparent = true })
hl.bind("Control_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { release = true, ignore_mods = true, non_consuming = true, transparent = true })
