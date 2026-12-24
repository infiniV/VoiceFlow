import json,urllib.request,urllib.parse
out={}
qs=['wispr flow','superwhisper','voiceink','"handy" dictation','aqua voice','willow voice','windows voice typing','macos dictation','dictation claude code','voice coding agent dictation','chatgpt voice dictation']
for q in qs:
  for p in range(0,4):
    u='https://hn.algolia.com/api/v1/search_by_date?'+urllib.parse.urlencode(dict(query=q,tags='comment',hitsPerPage=100,page=p))
    d=json.load(urllib.request.urlopen(u,timeout=30))
    for h in d['hits']: out[h['objectID']]=dict(id=h['objectID'],q=q,date=h['created_at'],story=h.get('story_title'),text=h['comment_text'])
    if p+1>=d['nbPages']: break
  print(q,d['nbHits'])
json.dump(list(out.values()),open('raw/hn.json','w'),indent=0); print(len(out))
