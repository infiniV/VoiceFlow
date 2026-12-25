import sys,json,random,collections
sys.path.insert(0,'/data/voiceflow-v2/wt/q-models/bench/stt'); import score as S
man={r['id']:r for r in S.load('manifest.jsonl')}
R='runs/cohere-transcribe-2.0-nano-Q8_0__compute=gpu__lang='
base={r['id']:r for r in S.load(R+'auto__policy=full__style=verbatim__all.jsonl')}
work={r['id']:r for r in S.load(R+'auto__policy=worker__style=verbatim.jsonl')}
clean={r['id']:r for r in S.load(R+'en__policy=full__style=clean.jsonl')}
def e(i,t): return S.edits(man[i]['ref'],t)[:2]
rnd=random.Random(1)
def cmp(name,a,b,sets):
    ids=[i for i in a if i in b and man[i]['set'] in sets]; P=[(e(i,a[i]['text']),e(i,b[i]['text'])) for i in ids]
    d=lambda q:100*(sum(y[0] for x,y in q)-sum(x[0] for x,y in q))/sum(x[1] for x,y in q)
    bs=sorted(d([P[rnd.randrange(len(P))] for _ in P]) for _ in range(2000)); print(f"{name:34}{'+'.join(sets):34} n{len(P):4} WER change {d(P):+.2f} points [{bs[50]:+.2f}, {bs[1949]:+.2f}]")
for s in (['dictation','technical','dictation-fan','dictation-noise5db'],['accents'],['indian-english'],['disfluent']): cmp('today\'s cuts vs whole clip',base,work,s); cmp('clean+en vs verbatim+auto',base,clean,s)
w=[json.loads(l) for l in open('wh/nano-q8-worker.jsonl')]; emp=[x for x in w if not x['text'].strip()]
print('whisper windows, worker: empty',len(emp),'with 0 decodes',sum(x['decodes']==0 for x in emp),'errors among empty',sum(bool(x.get('error')) for x in emp),'errors total',sum(bool(x.get('error')) for x in w))
raw={x['id']:x for x in map(json.loads,open('wh/nano-q8-raw.jsonl'))}; print('words kept',sum(len(x['text'].split()) for x in w),'of',sum(len(x['text'].split()) for x in raw.values()))
for s in ('dictation','technical','disfluent'):
  a={r['id']:r['text'] for r in S.load(f'text/{s}.jsonl')}
  for suf in('-learned','-gated'):
    b={r['id']:r['text'] for r in S.load(f'text/{s}{suf}.jsonl')}; ea=eb=n=bt=wo=0
    for i in a:
      x,y=e(i,a[i]),e(i,b[i]); ea+=x[0];eb+=y[0];n+=x[1];bt+=y[0]<x[0];wo+=y[0]>x[0]
    print(s+suf,len(a),f'{100*ea/n:.2f}->{100*eb/n:.2f} better {bt} worse {wo}')
print('scored clips/hours',len(base),round(sum(r['audio_ms'] for r in base.values())/3.6e6,2))
print(S.score.__doc__)
