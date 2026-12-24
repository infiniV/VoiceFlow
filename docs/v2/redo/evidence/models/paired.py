import sys,glob,os,re
sys.path.insert(0,'/data/voiceflow-v2/wt/q-models/bench/stt')
import score as S
man={r['id']:r for r in S.load('manifest.jsonl')}
sets=sys.argv[1].split(','); pat=sys.argv[2:] 
fs=sorted(glob.glob('runs/*.jsonl'))
T={}
for f in fs:
    n=os.path.basename(f)[:-6]
    if pat and not any(re.search(p,n) for p in pat): continue
    T[n]={r['id']:r for r in S.load(f) if r['set'] in sets}
ids=set.intersection(*[set(v) for v in T.values()])
print(len(ids),'shared clips')
for n,v in T.items():
    s=re.sub(r'cohere-transcribe-2.0-','co2-',n).replace('compute=','').replace('__style=verbatim','').replace('__lang=auto','')
    for st,m in S.score(man,[v[i] for i in sorted(ids)]).items():
        ex=' '.join(f"{k} {m[k]:.0f}" if k!='false_breaks' else f"fb/1k {m[k]:.1f}" for k in('end_f1','comma_f1','false_breaks','clean_wer','entity') if k in m)
        print(f"{s[:78]:78} {st:18} n{m['clips']:3} WER {m['wer']:5.2f} [{m['lo']:.1f}-{m['hi']:.1f}] empty {m['empty']} p50/95 {m['p50']:.0f}/{m['p95']:.0f} {ex}")
