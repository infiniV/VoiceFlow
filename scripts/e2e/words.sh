# shellcheck shell=bash
# Dictate, see the words while talking, correct the text, accept the suggested spelling, dictate again.
open_app

pm=$("$A" mark); text1=$(dictate first)
pill_says pill.sent_then_gone "$pm" "Recording Writing Sent Hidden"
printf '%s' "$text1" >"$RES/delivered1.txt"
[ "$(printf '%s' "$text1" | norm)" = "$SENTENCE" ] && pred PASS step2.jfk_delivered "\"$text1\"" || pred FAIL step2.jfk_delivered "got \"$text1\""
hist=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}')
row=$(echo "$hist" | jq_py '
it=[x for x in d.get("ok",{}).get("items",[]) if x.get("stt_model")=="'$MODEL_ID'"]
x=it[0] if it else {}
keys=["audio_ms","t_stt_ms","t_tail_ms","t_rules_ms","t_llm_ms","t_paste_ms"]
ok=len(it)==1 and isinstance(x.get("t_tail_ms"),int) and isinstance(x.get("t_paste_ms"),int) and (x.get("audio_ms") or 0)>0 and x.get("delivery")=={"Pasted":{"method":"FileSink"}}
print("OK" if ok else "BAD", len(it), " ".join(f"{k}={x.get(k)}" for k in keys), "release_to_paste_ms=%s" % ((x.get("t_tail_ms") or 0)+(x.get("t_rules_ms") or 0)+(x.get("t_paste_ms") or 0)), "delivery=%s" % json.dumps(x.get("delivery")))')
[ "${row%% *}" = OK ] && pred PASS step2.dictation_row "${row#* }" || pred FAIL step2.dictation_row "${row#* }"

# The pill shows words while somebody talks: soon, all along the take, and none once the key is up. The text of the take
# is the same without them, byte for byte. A computer that is too slow shows none, and its log says so.
# A look may take 300 ms for a user. The e2e build also goes on where it takes longer, so there the words may come later and
# in fewer steps, but they still have to come while somebody talks.
words() { # words <mark> <ms the slowest look took>: "ok|bad <what the take with that mark showed>"
  python3 -I -c '
import json, sys
lines = [json.loads(l) for l in open(sys.argv[1]).read().split("\n")[int(sys.argv[2]):-1]]
at = lambda name, has="": next((e["t_ms"] for e in lines if e["event"] == name and has in json.dumps(e["payload"])), None)
began, ended = at("PhaseEvent", "Recording"), at("PhaseEvent", "Transcribing")
words = [(e["t_ms"], e["payload"]["text"]) for e in lines if e["event"] == "WordsEvent"]
if not words or None in (began, ended): sys.exit(print("none"))
times = [t for t, _ in words]
gap = max(b - a for a, b in zip(times, times[1:] + [ended]))
first, steps, wait = (3500, 5, 4000) if int(sys.argv[3] or 0) <= 300 else (5000, 3, 6000)
ok = times[0] - began <= first and len(words) >= steps and gap <= wait and times[-1] <= ended
print("ok" if ok else "bad", f"first after {times[0] - began} ms, {len(words)} times, longest wait {gap} ms:", "".join(t for _, t in words))' "$VF_AGENT_DATA/e2e/events.jsonl" "$1" "${2:-}"
}
# One busy second is enough for the app to stop showing words, until a long clip was decoded fast: so look again.
for _ in 1 2 3 4; do
  looks=$(grep -h "looks for the pill" "$VF_AGENT_DATA"/logs/*.log | tail -1 | grep -o "[0-9]* looks.*")
  got=$(words "$pm" "$(grep -o "took [0-9]*" <<<"$looks" | grep -o "[0-9]*")")
  [[ $looks = *"too slow"* ]] || break
  say "INFO words.while_talking looks again: $looks"
  pm=$("$A" mark); dictate again >/dev/null
done
if [[ $got = ok* && $got = *"country can do for you"* ]]; then pred PASS words.while_talking "$got ($looks)"
else pred FAIL words.while_talking "$got ($looks)"; fi
live_words() { call set_settings "$(call get_settings | jq_py "s=d['ok']; s['ui']['live_words']=$1; print(json.dumps({'settings': s}))")" >/dev/null; }
live_words False
m=$("$A" mark); got=$(dictate without_words)
[ "$got" = "$text1" ] && [ "$(words "$m")" = none ] && pred PASS words.change_nothing "the same ${#got} characters without them" ||
  pred FAIL words.change_nothing "without: \"$got\", with: \"$text1\"; shown: $(words "$m")"
live_words True

edit_row() { # edit_row <said> <fixed>
  local e
  e=$(echo "$hist" | jq_py '
x=[x for x in d["ok"]["items"] if x["stt_model"]=="'$MODEL_ID'"][0]; print(json.dumps({"id": x["id"], "fin": x["pasted"].replace(sys.argv[1],sys.argv[2])}))' "$1" "$2" 2>/dev/null)
  call history_edit "${e:-{\}}"
}
# One everyday word is never the start of a rule, whatever it was changed to.
everyday=$(edit_row "Americans" "Amerikans")
[ "$(echo "$everyday" | jq_py 'print(d.get("ok"))')" = "[]" ] && pred PASS step3.everyday_word_not_suggested ||
  pred FAIL step3.everyday_word_not_suggested "$everyday"
# A correction only suggests: no rule may be active until the suggestion gets a yes.
asked=$(edit_row "fellow Americans" "phellow Amerikans")
active=$(call learning_metrics | jq_py 'print(d["ok"]["active_rules"], d["ok"]["candidates"])')
sid=$(echo "$asked" | jq_py 'print(*[s["id"] for s in d.get("ok",[]) if (s["heard"], s["term"]) == ("fellow Americans", "phellow Amerikans")])')
[ -n "$sid" ] && [ "$active" = "0 1" ] && pred PASS step3.edit_only_suggests "active and waiting rules: $active" ||
  pred FAIL step3.edit_only_suggests "active and waiting rules: $active; $asked"
learned=$(call suggestion_answer "{\"id\":${sid:-0},\"yes\":true}")
echo "$learned" | jq_py 'e=d["ok"]; sys.exit((e["heard_as"], e["term"], e["status"]) != (["fellow Americans"], "phellow Amerikans", "Active"))' &&
  pred PASS step3.suggestion_accepted "fellow Americans -> phellow Amerikans" || pred FAIL step3.suggestion_accepted "$learned"
text2=$(dictate second)
printf '%s' "$text2" >"$RES/delivered2.txt"
printf '%s' "$text2" | grep -q "phellow Amerikans" && pred PASS step3.second_delivery_learned "\"$text2\"" || pred FAIL step3.second_delivery_learned "got \"$text2\""
# Gone again, so every later take must bring back the words as they were said.
call dictionary_delete "{\"id\":$(echo "$learned" | jq_py 'print(d["ok"]["id"])')}" >/dev/null

# A snippet from an older version is said by its name.
snip=$(call dictionary_upsert '{"entry":{"id":0,"term":"fellow","heard_as":[],"kind":"Snippet","expansion":"dear old","apps":[],"source":"Manual","status":"Active","stt_bias":false,"case_sensitive":false,"hits":0,"misses":0,"created_at":"2026-12-01T00:00:00Z","last_used_at":null}}')
text3=$(dictate snippet)
printf '%s' "$text3" | grep -q "dear old Americans" && pred PASS step3.old_snippet_expands "\"$text3\"" || pred FAIL step3.old_snippet_expands "got \"$text3\" $snip"
call dictionary_delete "{\"id\":$(echo "$snip" | jq_py 'print(d.get("ok",{}).get("id",0))')}" >/dev/null

closing_checks
