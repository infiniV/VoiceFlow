import sys,re,html
s=open(sys.argv[1],errors='ignore').read()
s=re.sub(r'(?is)<(script|style|svg|noscript).*?</\1>',' ',s); s=re.sub(r'(?s)<[^>]+>','\n',s); s=html.unescape(s)
print(re.sub(r'\n\s*\n+','\n',s))
