import { createRequire } from "node:module"; import http from "node:http"; import fs from "node:fs"; import path from "node:path"; import { spawn } from "node:child_process";
const require = createRequire(process.env.PLAYWRIGHT_DIR + "/"); const { chromium } = require("playwright");
const types={".html":"text/html",".js":"text/javascript",".css":"text/css",".woff2":"font/woff2"};
const srv=http.createServer((q,r)=>{const f="."+new URL(q.url,"http://x").pathname;fs.readFile(f,(e,b)=>e?r.writeHead(404).end():r.writeHead(200,{"content-type":types[path.extname(f)]??"x"}).end(b))}); await new Promise(r=>srv.listen(0,"127.0.0.1",r));
const b=await chromium.launch({executablePath:process.env.HOME+"/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell",args:["--disable-gpu","--mute-audio"]});
const p=await b.newPage({viewport:{width:960,height:518}}); p.on("pageerror",e=>console.log("ERR",e.message)); await p.goto(`http://127.0.0.1:${srv.address().port}/motion.html`);
console.log("ms per frame: pill", await p.evaluate(()=>cost({w:176,h:40,res:1.25})), " setup screen", await p.evaluate(()=>cost({w:1120,h:460})));
const ff=spawn("ffmpeg",["-v","error","-y","-f","image2pipe","-r","30","-c:v","mjpeg","-i","-","-c:v","libx264","-pix_fmt","yuv420p","-crf","18","-movflags","+faststart","aurora.mp4"],{stdio:["pipe","inherit","inherit"]});
for(let i=0;i<270;i++){await p.evaluate(()=>frame()); const s=await p.screenshot({type:"jpeg",quality:95}); if(!ff.stdin.write(s)) await new Promise(r=>ff.stdin.once("drain",r));}
ff.stdin.end(); await new Promise(r=>ff.on("close",r)); await b.close(); srv.close();
