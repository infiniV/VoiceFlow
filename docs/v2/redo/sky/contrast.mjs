// Worst contrast of the page's text colours against the sky alone (text hidden), over the area each text covers.
import { createRequire } from "node:module"; import http from "node:http"; import fs from "node:fs"; import path from "node:path"; import { execFileSync } from "node:child_process";
const require = createRequire(process.env.PLAYWRIGHT_DIR + "/"); const { chromium } = require("playwright");
const types={".html":"text/html",".js":"text/javascript",".css":"text/css",".png":"image/png",".woff2":"font/woff2"};
const srv=http.createServer((q,r)=>fs.readFile("."+new URL(q.url,"http://x").pathname,(e,b)=>e?r.writeHead(404).end():r.writeHead(200,{"content-type":types[path.extname(new URL(q.url,"http://x").pathname)]??"x"}).end(b))); await new Promise(r=>srv.listen(0,"127.0.0.1",r));
const b=await chromium.launch({executablePath:process.env.HOME+"/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell",args:["--disable-gpu","--mute-audio"]});
const out=[];
for(const [f,q] of [["dictation",""],["dictation","state=failed"],["meetings",""],["meeting",""],["recording",""],["words",""],["settings",""],["onboarding","state=mic"]]) for(const th of ["dark","light"]){
 const p=await b.newPage({viewport:{width:1120,height:760}}); await p.goto(`http://127.0.0.1:${srv.address().port}/${f}.html?theme=${th}&${q}`); await p.evaluate(()=>document.fonts.ready); await p.waitForTimeout(700);
 const items=await p.evaluate(()=>{const o=[];const w=document.createTreeWalker(document.querySelector("#app"),NodeFilter.SHOW_TEXT);while(w.nextNode()){const n=w.currentNode;if(!n.data.trim())continue;const e=n.parentElement;if(e.closest(".sr,.btn.main,select,kbd,textarea,script"))continue;const r=document.createRange();r.selectNodeContents(n);const b=r.getBoundingClientRect();if(b.width<2||b.bottom<0||b.top>innerHeight||b.top<0||b.bottom>innerHeight)continue;if(getComputedStyle(e.closest(".acts")??e).opacity==="0")continue;o.push({t:n.data.trim().slice(0,28),c:getComputedStyle(e).color,x:b.x,y:b.y,w:b.width,h:b.height})}return o});
 await p.addStyleTag({content:"#app{visibility:hidden!important}#app *{visibility:hidden!important}#app canvas{visibility:visible!important}"}); const png=`/tmp/sky-bg.png`; await p.screenshot({path:png}); await p.close(); fs.writeFileSync("/tmp/sky-items.json",JSON.stringify(items));
 process.stdout.write(`${f} ${q} ${th}: `+execFileSync("python3",["-c",`
import json;from PIL import Image
im=Image.open("/tmp/sky-bg.png").convert("RGB");lin=lambda v:(v/255/12.92 if v/255<=.04045 else ((v/255+.055)/1.055)**2.4)
L=lambda c:.2126*lin(c[0])+.7152*lin(c[1])+.0722*lin(c[2])
import re;w=(99,"")
for i in json.load(open("/tmp/sky-items.json")):
  c=[float(v) for v in re.findall(r"[0-9.]+",i["c"])][:3];a=L(c)
  for x in range(int(i["x"]),min(1119,int(i["x"]+i["w"])),6):
    for y in range(int(i["y"]),min(759,int(i["y"]+i["h"])),5):
      b=L(im.getpixel((max(0,x),y)));k=(max(a,b)+.05)/(min(a,b)+.05)
      if k<w[0]:w=(k,i["t"])
print("worst %.1f:1  (%s)"%w)`]).toString())}
await b.close();srv.close();
