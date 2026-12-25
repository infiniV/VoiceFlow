import sys,csv,json
sys.path.insert(0,'/data/voiceflow-v2/wt/q-models/bench/stt')
import score as S
csv.field_size_limit(10**9)
man={r['id']:r for r in S.load('manifest.jsonl')}
names={"en-dictation":"dictation","en-dictation-noise":"dictation-fan","en-dictation-whisper":"whispered"}
by={}
for r in csv.DictReader(open('raw/hey-lemon_streaming-dictation-asr/outputs/clips/2026-10-15-all-engines.tsv'),delimiter='\t',quoting=csv.QUOTE_NONE):
    if r['set'] not in names or r['run']!='0': continue
    i=names[r['set']]+'/'+r['clip'].split('/')[1]
    if i not in man: continue
    by.setdefault(r['engine'],[]).append({'id':i,'set':names[r['set']],'text':r['transcript'],'audio_ms':man[i]['s']*1000,'decode_ms':1,'latency_ms':float(r['latency_ms'] or 0),'error':r['error']})
print(f"{'engine':32} set            clips  WER [95%]          endF1 commaF1 falsebreaks/1k p50ms errs")
for e,rows in by.items():
    for s,m in S.score(man,rows).items():
        print(f"{e:32} {s:14} {m['clips']:3} {m['wer']:5.1f} [{m['lo']:.1f}-{m['hi']:.1f}] {m['end_f1']:5.0f} {m['comma_f1']:5.0f} {m['false_breaks']:5.1f} {m['p50']:6.0f} {m['errors']}")
