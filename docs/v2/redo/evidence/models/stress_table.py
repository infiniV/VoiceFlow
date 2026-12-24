import json,sys,glob,os
base={}
T={}
for f in sorted(glob.glob('stress/*.jsonl')):
    rows=[json.loads(l) for l in open(f)]; n=os.path.basename(f)[:-6]; T[n]=rows
ref={r['id'].split('/',1)[1]:len(r['text'].split()) for r in T['cohere-transcribe-2.0-nano-Q8_0'] if r['set']=='plain'}
sets=[]
for r in T['cohere-transcribe-2.0-nano-Q8_0']:
    if r['set'] not in sets: sets.append(r['set'])
print('empty(/n) or near-empty(<40% of plain words)');print(f"{'':16}"+''.join(f"{n.replace('cohere-transcribe-2.0-','').replace('-Q8_0','')[:15]:>16}" for n in T))
for s in sets+['TOTAL']:
    line=f'{s:16}'
    for n,rows in T.items():
        x=[r for r in rows if s in(r['set'],'TOTAL')]; e=[r for r in x if not r['text'].strip()]; g=[r for r in e if r['decodes']==0]
        p=[r for r in x if r['text'].strip() and len(r['text'].split())<0.4*ref[r['id'].split('/',1)[1]]]
        line+=f"{str(len(e))+('g'+str(len(g)) if g else '')+'+'+str(len(p))+'/'+str(len(x)):>16}"
    print(line)
