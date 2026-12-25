# shellcheck shell=bash
# Setup, step 3, on a data dir where setup is not done: the key works before the speech model is there, that take is
# kept, and it is written down when the model arrives. Then a dictation through the key gives its text. This does not cover
# the page (vitest and scripts/setup-shots.mjs do), a real download, a real microphone or a real paste (LAPTOP-CHECKS.md).
open_app # its models are the ones that arrive
MAIN_DATA=$VF_AGENT_DATA
MODELS_FROM=$MAIN_DATA/models
out=$(VF_AGENT_MODELS=0 "$A" start 2>&1)
SETUP_DATA=$(echo "$out" | sed -n 's/^DATA=//p')
if [ -z "$SETUP_DATA" ]; then
  pred FAIL setup.launch "$out"
else
  VF_AGENT_DATA=$SETUP_DATA
  SINK=$SETUP_DATA/e2e/delivered.txt
  # set_settings and not select_model, which would download from the network.
  s=$(call get_settings)
  call set_settings "$(echo "$s" | jq_py "s=d['ok']; s['stt'].update(model='$MODEL_ID', compute='Cpu'); print(json.dumps({'settings': s}))")" >/dev/null
  here=$(call list_models | jq_py 'print(*[r["status"] for r in d["ok"] if r["selected"]])')
  [ "$(echo "$s" | jq_py 'print(d["ok"]["general"]["onboarding_done"])')" = False ] && [ "$here" = Missing ] &&
    pred PASS setup.not_done_and_no_model || pred FAIL setup.not_done_and_no_model "model $here"

  waiting_take() { # one hold of the talk key without a speech model; prints its row
    local m; m=$("$A" mark)
    key true "\"audio\":\"$1\""
    "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null
    key false
    "$A" wait TakeEvent --since "$m" --timeout 30 >/dev/null || { echo '{}'; return; }
    newest
  }
  by_id() { call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py "print(json.dumps(next((x for x in d['ok']['items'] if x['id'] == $1), {})))"; }
  TAP=$MAIN_DATA/tap.wav
  python3 -I -c "
import array,random,sys,wave
random.seed(3); w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(array.array('h', (random.randint(-60,60) for _ in range(12800))).tobytes()); w.close()" "$TAP"
  n=$(sink_size)
  spoken=$(waiting_take "$CLIP"); low=$(waiting_take "$QUIET"); tap=$(waiting_take "$TAP")
  row_is setup.kept_while_the_model_is_missing "$spoken" "is not downloaded" 3300 "$n"
  row_is setup.quiet_one_is_kept_too "$low" "is not downloaded" 3300 "$n"
  row_is setup.empty_tap_is_kept_too "$tap" "is not downloaded" 700 "$n"

  # Step 2: no microphone, then one is connected and the user presses Look again before the app noticed it.
  none=$(call mic_test '{"on":true}' 2>&1); call fake_mic "{\"path\":\"$CLIP\",\"told\":false}" >/dev/null
  late=$(call mic_test '{"on":true}' 2>&1); open=$(mic_is 'o["open"]'); call mic_test '{"on":false}' >/dev/null
  [[ $none == *no_mic* && $late != *err* && $open = True ]] && pred PASS setup.microphone_connected_late "$none, then $late" ||
    pred FAIL setup.microphone_connected_late "$none, then $late, open $open"
  call fake_mic '{"path":null}' >/dev/null

  # The model arrives. Both files are there before the call, so nothing is fetched.
  cp -P "$MODELS_FROM"/*.gguf "$SETUP_DATA/models/"
  if [ "$(call list_models | jq_py 'print(*[r["status"] for r in d["ok"] if r["selected"]])')" = Ready ]; then
    m=$("$A" mark)
    call download_model "{\"id\":\"$MODEL_ID\"}" >/dev/null
    # Oldest first, so the tap comes last.
    "$A" wait TakeEvent --contains "\"id\":$(field "$tap" id)," --since "$m" --timeout 60 >/dev/null || say "INFO no TakeEvent after the model arrived"
    written() { # written <name> <row before>: its text is in history now, and nowhere else
      local row; row=$(by_id "$(field "$2" id)")
      [[ $(field "$row" pasted) == *"fellow Ameri"[ck]ans* ]] && row_is "$1" "$row" Retry 3300 "$n" || pred FAIL "$1" "$row"
    }
    written setup.written_when_the_model_arrives "$spoken"
    # The speech worker's own rules hold here too: a voice the gate misses is written, and no words are made up.
    written setup.quiet_one_is_written "$low"
    row=$(by_id "$(field "$tap" id)")
    [ -z "$(field "$row" raw)" ] && row_is setup.empty_tap_stays_empty "$row" Empty 700 "$n" || pred FAIL setup.empty_tap_stays_empty "$row"
    hotkey_take setup.key_voice_text hold 0
  else
    pred FAIL setup.written_when_the_model_arrives "the linked model is not Ready"
  fi
  end_setup
  VF_AGENT_DATA=$MAIN_DATA
fi
