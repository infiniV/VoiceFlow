"""Can file names be resolved from speech with a local repo index? Counts only."""
import subprocess,re,time,collections,os,sys,glob
def spoken(s):
    s=re.sub(r'([a-z0-9])([A-Z])',r'\1 \2',s); return re.sub(r'[^a-z0-9]+',' ',s.lower()).strip()
for r in sys.argv[1:]:
    t=time.time(); fs=[f for f in subprocess.run(['git','-C',r,'ls-files','-z'],capture_output=True,text=True).stdout.split('\0') if f]; ms=(time.time()-t)*1000
    full=collections.Counter(); stem=collections.Counter()
    for f in fs:
        b=os.path.basename(f); st,ext=os.path.splitext(b)
        full[spoken(st)+' dot '+ext[1:]]+=1; stem[spoken(st)]+=1
    n=len(fs); u=sum(1 for f in fs if full[spoken(os.path.splitext(os.path.basename(f))[0])+' dot '+os.path.splitext(f)[1][1:]]==1)
    one=sum(1 for s in stem if ' ' not in s)
    print(f'{os.path.basename(r):14} files={n} ls-files={ms:.0f}ms unique "<stem> dot <ext>"={u} ({100*u/max(n,1):.0f}%)  distinct stems={len(stem)} single-word stems={one} ({100*one/max(len(stem),1):.0f}%)')
