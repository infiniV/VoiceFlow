import json,soundfile as sf,random,os
rnd=random.Random(5); out=[]
for l in open('manifest-whisper.jsonl'):
    r=json.loads(l); x,_=sf.read(r['audio'],dtype='int16')
    for w in range(10):
        n=min(len(x),int(rnd.uniform(3,15)*16000)); k=rnd.randrange(len(x)-n+1); y=x[k:k+n]
        p=f"clips/whwin/{r['id'].split('/')[1]}-{w}.wav"; os.makedirs('clips/whwin',exist_ok=True); sf.write(p,y,16000,subtype='PCM_16')
        out.append(dict(id=f"whwin/{r['id'].split('/')[1]}-{w}",set='whwin',audio=os.path.abspath(p),ref='',s=n/16000))
open('manifest-whwin.jsonl','w').writelines(json.dumps(o)+'\n' for o in out); print(len(out),sum(o['s'] for o in out)/60)
