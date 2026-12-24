import sys; sys.path.insert(0,'/data/voiceflow-v2/wt/q-models/bench/stt'); import score as S
man={r['id']:r for r in S.load('manifest.jsonl')}
def raww(t): return [w.strip('.,?!;:"').replace('’',"'") for w in t.split()]
for s in ('dictation','technical','disfluent'):
    for suf in sys.argv[1:]:
        a={r['id']:r['text'] for r in S.load(f'text/{s}.jsonl')}; b={r['id']:r['text'] for r in S.load(f'text/{s}{suf}.jsonl')}
        ea=eb=w=0; better=worse=touched=0
        for i in a:
            x=S.edits(man[i]['ref'],a[i]); y=S.edits(man[i]['ref'],b[i]); ea+=x[0]; eb+=y[0]; w+=x[1]
            touched+=a[i]!=b[i]; better+=y[0]<x[0]; worse+=y[0]>x[0]
        print(f'{s:10}{suf:12} WER {100*ea/w:.2f} -> {100*eb/w:.2f}; clips changed {touched}/{len(a)}, better {better}, worse {worse}')
