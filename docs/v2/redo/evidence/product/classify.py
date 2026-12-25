"""Keyword counts over public reviews/issues. Themes are not exclusive. Run: python3 classify.py [theme-to-sample]"""
import json,re,sys,random
T={
 'lost_or_empty': r"\blos(e|es|t|ing)\b.{0,60}(dictat|record|transcri|text|note|work|convers|audio|word|everything)|(dictat|record|transcri|text|note|audio|words?).{0,50}(\blost\b|\bgone\b|disappear|vanish|never (appear|show|sav))|no voice found|no speech detected|empty (transcri|result|text)|nothing (is |was |gets )?(happen|transcri|record|appear|paste)|(not|n't|failed to|fails to) (save|recover|transcribe|capture)|blank (transcri|text)",
 'paste_not_landing': r"(not|n't|never|fail\w*|stop\w*|unable to|cannot) .{0,25}(paste|pasting|insert|typing|type into)|past(e|es|ing) .{0,30}(fail|not work|wrong|clipboard|old|instead)|clipboard instead|wrong (window|field)|auto-?paste",
 'hotkey_or_stuck': r"(hotkey|shortcut|push.to.talk|\bptt\b|fn key|keybind).{0,60}(not|n't|stop|fail|broken|stuck|conflict|never|unable|doesn|ignored|lost|dead)|(not|n't|stop\w*|fail\w*|broken|stuck|unable).{0,40}(hotkey|shortcut|push.to.talk|keybind)|stuck (on|in|at)|won'?t stop|keeps? recording",
 'slow_or_laggy': r"\bslow\b|\bslower\b|laggy|\blag(s|ging)?\b|takes? (too long|forever|a while|minutes)|latency|delay(ed|s)?\b|sluggish",
 'first_words_clipped': r"(first|beginning|initial|last|final|opening|closing).{0,25}(word|second|syllable|letter|character|speech|sentence).{0,40}(cut|miss|drop|lost|clip|swallow|skip|truncat)|(cut|miss|drop|clip|truncat)\w*.{0,25}(first|beginning|start|last|end)\b.{0,20}",
 'accuracy_or_rewrites': r"inaccura|accura(te|cy).{0,30}(bad|poor|wors|not|n't|declin|drop)|(not|n't|less|poor|bad|wors\w*).{0,20}accura|wrong word|hallucin|misheard|mishear|garbl|(chang|rewrit|rephras|alter|paraphras)\w*.{0,20}(what i|my word|the word|meaning|said)|gets? .{0,15}wrong|made up|makes? up",
 'price_or_paywall': r"subscri|\bprice|pricing|expensive|paywall|\$ ?\d|cost\b|free (trial|tier|version|plan)|word limit|weekly limit|limit(ed)? words|refund|cancel(l)?(ing|ation)? (my|the|your)|charg(e|ed|ing)\b",
 'privacy_account_cloud': r"privacy|\bspy|spies|surveil|screenshot|data collection|(send|sent|upload)\w*.{0,30}(server|cloud)|\btrack(ing|s)? (me|you|every)|(create|need|require|force)\w* .{0,15}(account|log ?in|sign)|\btelemetry|third.part|my data|your data",
 'crash_or_resources': r"crash|freez|\bhang(s|ing)?\b|high cpu|cpu usage|memory (leak|usage)|\bram\b|battery|resource (hog|heavy|intens)",
 'mic_or_bluetooth': r"airpod|bluetooth|(wrong|switch\w*|select\w*|detect\w*|default).{0,20}(mic|microphone|input device)|(mic|microphone).{0,30}(not|n't|stop|fail|wrong|switch)",
 'multilingual': r"(multi|bi)lingual|(switch|chang|detect|mix|wrong)\w*.{0,20}language|language.{0,20}(switch|wrong|detect|mix)|translat(es|ed|ing) (it|to|into|everything)|hinglish|accent",
 'learns_or_vocab': r"custom (word|vocab|dict)|dictionary|vocabular|learn(s|ed|ing)? .{0,30}(my|from|correct|word|name)|proper noun|jargon|technical term",
}
C={k:re.compile(v,re.I|re.S) for k,v in T.items()}
S={}
a=json.load(open('raw/appstore.json'))
for n in ['wispr','superwhisper','willow','aqua']:
    S[f'{n} <=3*']=[f"{r['title']}. {r['text']}" for r in a if r['app']==n and r['rating']<=3]
for n in ['Handy','VoiceInk','openwhispr','FluidVoice']:
    S[n]=[x['t'] for x in json.load(open(f'raw/issues_{n}.json'))]
if __name__=='__main__':
    if len(sys.argv)>1:
        random.seed(3)
        for s,v in S.items():
            h=[t for t in v if C[sys.argv[1]].search(t)]; random.shuffle(h)
            print('##',s,len(h)); [print('  -',t[:260].replace('\n',' ')) for t in h[:int(sys.argv[2])]]
    else:
        print('theme'.ljust(24),*[s[:14].rjust(15) for s in S]); print('n'.ljust(24),*[str(len(v)).rjust(15) for v in S.values()])
        for k,c in C.items():
            print(k.ljust(24),*[f"{(m:=sum(bool(c.search(t)) for t in v))} ({100*m/len(v):.0f}%)".rjust(15) for v in S.values()])
