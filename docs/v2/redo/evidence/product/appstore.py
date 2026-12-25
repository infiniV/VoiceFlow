import json,urllib.request,time
apps={'wispr':6497229487,'superwhisper':6471464415,'willow':6753057525,'aqua':6759074969}
out=[]
for n,i in apps.items():
  for c in ['us','gb','ca','au','in','de']:
    for p in range(1,11):
      try:
        d=json.load(urllib.request.urlopen(f"https://itunes.apple.com/{c}/rss/customerreviews/page={p}/id={i}/sortby=mostrecent/json",timeout=20))
      except Exception as e:
        print(n,c,p,e); break
      es=d.get('feed',{}).get('entry',[])
      if isinstance(es,dict): es=[es]
      es=[e for e in es if 'im:rating' in e]
      if not es: break
      for e in es: out.append(dict(app=n,country=c,rating=int(e['im:rating']['label']),version=e['im:version']['label'],title=e['title']['label'],text=e['content']['label'],date=e.get('updated',{}).get('label'),id=e['id']['label']))
      time.sleep(.2)
u={r['id']:r for r in out}; out=list(u.values())
json.dump(out,open('raw/appstore.json','w'),indent=0)
from collections import Counter
for n in apps:
  s=[r for r in out if r['app']==n]; print(n,len(s),sorted(Counter(r['rating'] for r in s).items()), min((r['date'] for r in s),default=None))
