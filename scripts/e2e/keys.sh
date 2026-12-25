# shellcheck shell=bash
# The hotkey path: `hotkey` moves a fake key through the real watchdog, tracker, reducer and paste wait. The sink writes
# an escape code if the paste is sent while a key is down.
open_app
hotkey_take hotkey.tap_tap 0.1 0.1
hotkey_take hotkey.hold hold 0
hotkey_take hotkey.slow_second_press 0.1 0.4
# A desktop that has reported releases and then misses one: the key may still be down, so the text is only copied.
pm=$("$A" mark); hotkey_take hotkey.one_release_lost 0.1 0.4 true false copied
pill_says pill.not_pasted "$pm" "Recording Writing Copied:CtrlV:failed"
# Binds that never report a release: known after the first missing one, so the paste stops waiting for it.
hotkey_take hotkey.no_releases 0.1 0.4 false false

# AI cleanup against a local fake provider: it works, and neither its reply, its error nor the take reaches a log.
python3 -I -c "
import http.server, json, re, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        said = json.loads(self.rfile.read(int(self.headers['content-length'])))['messages'][-1]['content']
        said = re.sub('</?transcript>', '', said).strip()
        bad = self.path.startswith('/bad')
        body = {'error': {'message': 'cannot process: ' + said}} if bad else {'choices': [{'message': {'content': said + '!'}, 'finish_reason': 'stop'}]}
        body = json.dumps(body).encode()
        self.send_response(400 if bad else 200); self.send_header('content-length', str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
s = http.server.HTTPServer(('127.0.0.1', 0), H); print(s.server_port, flush=True); s.serve_forever()" >"$RES/llm-port" 2>"$RES/llm.log" &
LLM_PID=$!
for _ in $(seq 50); do [ -s "$RES/llm-port" ] && break; sleep 0.1; done
PORT=$(cat "$RES/llm-port")
use_provider() { # use_provider <good|bad>
  call provider_upsert "{\"provider\":{\"id\":\"fake-$1\",\"kind\":\"OpenAiCompatible\",\"name\":\"Fake\",\"base_url\":\"http://127.0.0.1:$PORT/$1\",\"default_model\":\"m\"},\"api_key\":null}" >/dev/null
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['cleanup'].update(enabled=True, provider='fake-$1'); print(json.dumps({'settings': s}))")" >/dev/null
}
use_provider good; hotkey_take cleanup.applied hold 0
[ "$(tail -c 1 "$SINK")" = "!" ] && pred PASS cleanup.reply_used || pred FAIL cleanup.reply_used "$(tail -c 60 "$SINK")"
use_provider bad; hotkey_take cleanup.failed_still_pastes hold 0
kill "$LLM_PID"
call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['cleanup']['enabled']=False; print(json.dumps({'settings': s}))")" >/dev/null

closing_checks
