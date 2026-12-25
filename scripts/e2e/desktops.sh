# shellcheck shell=bash
# Pasting on GNOME and KDE: the app is told the facts of such a desktop (VOICEFLOW_FACTS) and picks its way to paste from
# them. The desktop in memory takes keys only by the ways that are there. Not covered: real keys, the real question of the
# desktop, a real window in front (vf-output's tests use stand-ins, LAPTOP-CHECKS.md U17 has the rest).
on_desktop() { # on_desktop <name> <facts>
  local out
  SETUP_NAME=$1
  out=$(VOICEFLOW_FACTS=$2 "$A" start 2>&1)
  SETUP_DATA=$(echo "$out" | sed -n 's/^DATA=//p')
  [ -n "$SETUP_DATA" ] || { pred FAIL "$1.launch" "$out"; return 1; }
  VF_AGENT_DATA=$SETUP_DATA
  SINK=$SETUP_DATA/e2e/delivered.txt
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['stt']['compute']='Cpu'; print(json.dumps({'settings': s}))")" >/dev/null
  call select_model "{\"id\":\"$MODEL_ID\"}" | grep -q '"ok"' || { pred FAIL "$1.model"; return 1; }
}
says_of_pasting() { # says_of_pasting <name> <state method fix>: the paste row of the system check
  local got
  got=$(call get_capabilities | jq_py 'r=next(r for r in d["ok"]["rows"] if r["capability"] == "paste"); print(r["state"], r["method"], *(r["fix"] or ["nothing"]))')
  [ "$got" = "$2" ] && pred PASS "$1" "$got" || pred FAIL "$1" "want $2, got $got"
}
pastes_by() { # pastes_by <name> <method>
  local r n before bad=
  before=$(clip_has) # comes back after a paste that landed; a refused one before this left its text there
  pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
  [ -n "$(field "$r" pasted)" ] && [ "$(tail -c +$((n + 1)) "$SINK")" = "$(field "$r" pasted)" ] || bad="the window did not get the text"
  deliver_is "$1" "$r" "x == {'Pasted': {'method': '$2'}}" "$bad" "$before"
  pill_says "$1.pill" "$pm" "Recording Writing Sent Hidden"
}
only_copies() { # only_copies <name> <part of the reason>
  local r n bad=
  pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
  [ -n "$(field "$r" pasted)" ] && [ "$(sink_size)" = "$n" ] || bad="no text, or a window got it"
  deliver_is "$1" "$r" "'$2' in x['NotPasted']['reason']" "$bad" "$(field "$r" pasted)"
  pill_says "$1.pill" "$pm" "Recording Writing Copied:CtrlV:failed"
}
for name in GNOME KDE; do
  low=desktop.${name,,}
  facts="\"session_type\":\"wayland\",\"wayland_display\":true,\"desktop\":\"$name\""
  if on_desktop "$low.package" "{$facts,\"uinput_writable\":true,\"portal\":{\"running\":true,\"remote_desktop\":7}}"; then
    says_of_pasting "$low.package.check" "Ok Uinput nothing"
    pastes_by "$low.package.paste" Uinput
  fi
  end_setup
  if on_desktop "$low.appimage" "{$facts,\"portal\":{\"running\":true,\"remote_desktop\":7}}"; then
    says_of_pasting "$low.appimage.check" "Missing RemoteDesktop Allow"
    only_copies "$low.appimage.not_allowed_yet" "has not allowed"
    call allow_paste >/dev/null
    says_of_pasting "$low.appimage.check_after" "Ok RemoteDesktop nothing"
    pastes_by "$low.appimage.paste" RemoteDesktop
  fi
  end_setup
done
# The desktop reports the app's own Ctrl V as the talk key: no new take may start from it. A talk key the paste can't press
# shows that the desktop really does report it: that take finds no microphone.
hears_itself() { # hears_itself <talk key as JSON>: one dictation with that talk key; sets pm
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['hotkeys']['hold']=$1; print(json.dumps({'settings': s}))")" >/dev/null
  pm=$("$A" mark); take "$CLIP" stop >/dev/null
}
if VOICEFLOW_HEARS_ITSELF=1 on_desktop desktop.own_keys "{$facts,\"uinput_writable\":true,\"portal\":{\"running\":true}}"; then
  hears_itself "['Ctrl', {'Char': 'v'}]"
  sleep 1
  pill_says desktop.own_keys.start_nothing "$pm" "Recording Writing Sent Hidden"
  hears_itself "['Ctrl', 'Super']"
  "$A" wait PillEvent --contains NoMic --since "$pm" --timeout 10 >/dev/null &&
    pred PASS desktop.own_keys.another_key_does || pred FAIL desktop.own_keys.another_key_does "the desktop did not report the keys"
fi
end_setup
if on_desktop desktop.no_way "{$facts,\"portal\":{\"running\":true}}"; then
  says_of_pasting desktop.no_way.check "Missing None Command"
  only_copies desktop.no_way.copies "could not press"
fi
end_setup
VF_AGENT_DATA=""
