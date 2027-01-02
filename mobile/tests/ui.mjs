// Functional browser test. Only a new, empty profile and an ephemeral loopback
// fixture are used. No real host, user account, provider or platform key.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { spawn } from 'node:child_process'
import { mkdtemp, rm, mkdir, readFile, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { once } from 'node:events'
import { setTimeout as wait } from 'node:timers/promises'

const web=new URL('../web/',import.meta.url)
const output=new URL('../.build/test/',import.meta.url)
const chrome=process.env.CHROME || (process.platform==='darwin'?'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome':'chromium')
const agentFiles=[
 'codex.png','agy.png','claude.svg','kimi.png','grok.svg',
 'mcode.png','zcode.png','qoder.png','traecli.svg','pi.svg',
 'opencode.svg','cursor-agent.svg','qwen.png','dsh.svg'
].map(file=>'agents/'+file)
const knownAgents=agentFiles.map(file=>file.split('/')[1].split('.')[0])
const languages=['zh-CN','fr','en','ja','ko','de']
const titles=['Stars 移动端','Stars Mobile','Stars Mobile','Stars モバイル','Stars 모바일','Stars Mobile']
const mobileSettings=['设置 → 移动端连接','Réglages → Accès mobile','Settings → Mobile Access','設定 → モバイル接続','설정 → 모바일 연결','Einstellungen → Mobiler Zugriff']
const botTabs=['任务助手','Assistants','Bots','タスクアシスタント','작업 도우미','Assistenten']
const approvals=['待审批','À approuver','Approval needed','承認待ち','승인 대기','Freigabe offen']
const flags=['cn','fr','us','jp','kr','de'].map(code=>'flags/'+code+'.svg')
// The native shells read this local file independently of the web view.
const nativeStrings=JSON.parse(await readFile(new URL('native.json',web),'utf8'))
assert.deepEqual(Object.keys(nativeStrings).sort(),[...languages].sort())
for(const code of languages){
 const entries=nativeStrings[code]
 assert.deepEqual(Object.keys(entries).sort(),Object.keys(nativeStrings['zh-CN']).sort(),code)
 assert(Object.values(entries).every(text=>text.trim()),code)
 assert.equal(entries.speech.split('-')[0],code.split('-')[0])
}
const untrusted=['shell','unknown','__proto__','toString','../icon','"><img src=x onerror=alert(1)>']
const feed=[
 {id:'plan',kind:'approval',job:14,session:7,title:'Checkout · 迁移前确认',text:'接口检查通过。确认后生成数据库迁移计划。',added:37,deleted:6},
 {id:'waiting',kind:'waiting',session:7,title:'Codex · 等待答复',text:'是否继续执行单元测试？',added:8,deleted:1},
 {id:'question',kind:'question',job:10,title:'需要选择环境',text:'应使用哪个测试环境？',added:8,deleted:1},
 {id:'approval',kind:'approval',job:11,title:'任务助手等待授权',text:'运行本地构建',added:0,deleted:0},
 {id:'native',kind:'native',job:12,session:7,title:'原生安全确认',text:'<img src=x onerror=alert(1)>',added:0,deleted:0},
 {id:'job',kind:'bot',job:13,status:'running',title:'@dev',text:'已提交回复，等待执行结果'},
 {id:'done',kind:'done',title:'测试完成',text:'全部通过',added:0,deleted:0}
]
const state={
 workspace:{id:1,name:'我的工作区'},projects:[{id:5,name:'checkout'}],
 host:'Studio',pushEnabled:false,pushKey:Buffer.from([4,...Array(64).fill(123)]).toString('base64url'),profiles:[{id:1,label:'Work'},{id:2,label:'Personal'}],profile:1,
 quota:[{profile:1,agent:'codex',five:18,week:24.5}],
 sessions:[{id:7,agent:'codex',project:'checkout',status:'等待输入',live:true,profile:1,tokens:243863,cost:.39,summary:'服务端适配已完成',added:37,deleted:6},
   ...knownAgents.slice(1).concat(untrusted).map((agent,i)=>({id:i+8,agent,project:'checkout',status:'已停止',live:false,profile:1,tokens:0}))],
 bots:[{id:1,name:'审查助手',agent:'claude',enabled:true},{id:2,name:'备用助手',agent:'constructor',enabled:false}],
 feed,activity:[feed.at(-1)]}
const received=[],failures=[]
let paired=false,origin,iconsOffline=false
const mime={js:'text/javascript',css:'text/css',html:'text/html',svg:'image/svg+xml',png:'image/png',webmanifest:'application/manifest+json'}
const server=createServer(async(req,res)=>{
 try{
  const json=body=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify(body))}
  if(req.url.startsWith('/api/')){
    let raw='';for await (const chunk of req)raw+=chunk
    if(req.method==='POST'&&req.headers.origin!==origin)throw Error('Unexpected POST origin '+req.headers.origin)
    if(req.url==='/api/pair'){
      const pair=JSON.parse(raw)
      if(pair.code!=='12345678'){res.statusCode=403;return json({error:'配对失败'})}
      assert.equal(pair.name,titles[0])
      paired=true
      return json({token:'temporary-fixture',host:'Studio'})
    }
    assert(paired&&req.headers.authorization==='Bearer temporary-fixture')
    if(req.url==='/api/state')return json(state)
    const action=JSON.parse(raw);received.push(action)
    if(action.action==='unpair')paired=false
    if(action.action==='subscribe')state.pushEnabled=true
    if(action.action==='unsubscribe')state.pushEnabled=false
    if(action.action==='diff')return json({ok:true,branch:'wt/fixture',added:1,deleted:1,revision:'checked-tree',diff:'@@ -1 +1 @@\n-before\n+after'})
    return json({ok:true,message:'已提交'})
  }
  const file=req.url==='/'?'index.html':req.url.slice(1)
  if(agentFiles.includes(file)||flags.includes(file)||file==='i18n.js'){
    assert.equal(req.headers.authorization,undefined)
    if(iconsOffline){req.socket.destroy();return}
  }
  else if(!/^(index\.html|app\.js|style\.css|sw\.js|manifest\.webmanifest|icon(-192\.png|-512\.png|\.svg))$/.test(file)){
    if(/^(agents|flags)\//.test(file))failures.push('Unexpected asset request: '+file)
    res.writeHead(404);return res.end()
  }
  res.setHeader('Content-Type',mime[file.split('.').at(-1)])
  res.end(await readFile(new URL(file,web)))
 }catch(err){failures.push(err.message);res.writeHead(500);res.end('{"error":"fixture failure"}')}
})
await mkdir(output,{recursive:true})
server.listen(0,'127.0.0.1')
await once(server,'listening')
origin='http://127.0.0.1:'+server.address().port
const dir=await mkdtemp(join(tmpdir(),'stars-browser-test-'))
const proc=spawn(chrome,['--headless','--remote-debugging-pipe','--user-data-dir='+dir,'--no-first-run','--disable-sync','--no-default-browser-check','--disable-background-networking','--disable-component-update','--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','about:blank'],{stdio:['ignore','ignore','pipe','pipe','pipe']})
const calls=new Map()
let seq=0,sessionId,buffer='',log=''
proc.stderr.on('data',s=>{log=(log+s).slice(-1500)})
proc.stdio[4].setEncoding('utf8').on('data',s=>{
 buffer+=s
 for(let end;(end=buffer.indexOf('\0'))>=0;){
  const msg=JSON.parse(buffer.slice(0,end));buffer=buffer.slice(end+1)
  if(msg.id){calls.get(msg.id)?.(msg);calls.delete(msg.id)}
  if(msg.method==='Runtime.exceptionThrown')failures.push(msg.params.exceptionDetails.exception?.description||'JS exception')
 }
})
const cdp=(method,params={})=>new Promise((resolve,reject)=>{
 const id=++seq
 const timer=setTimeout(()=>reject(Error('Timeout '+method+' '+log)),7000)
 calls.set(id,m=>{clearTimeout(timer);if(m.error)reject(Error(m.error.message));else resolve(m.result)})
 proc.stdio[3].write(JSON.stringify({id,method,params,sessionId})+'\0')
})
async function evaluate(expression){
 const ret=await cdp('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true,userGesture:true})
 if(ret.exceptionDetails)throw Error(ret.exceptionDetails.exception.description)
 return ret.result.value
}
async function until(expression){
 for(let i=0;i<100;i++){if(await evaluate(expression))return;await wait(35)}
 throw Error('Timeout '+expression+' :: '+await evaluate('document.body.innerText')+' '+failures)
}
const query=(selector,index=0)=>'document.querySelectorAll('+JSON.stringify(selector)+')['+index+']'
const click=async(selector,index=0)=>{
 await until('!!'+query(selector,index))
 await evaluate(query(selector,index)+'.click()')
 await wait(45)
}
const put=(selector,value)=>evaluate(query(selector)+'.value='+JSON.stringify(value))
async function language(code){
 const select='select[data-language]'
 await put(select,code)
 await evaluate(query(select)+'.dispatchEvent(new Event("change",{bubbles:true}))')
 await until('document.documentElement.lang==='+JSON.stringify(code)+'&&document.querySelector(".language img")?.naturalWidth>0')
 assert.equal(await evaluate(query('.language img')+'.getAttribute("src")'),flags[languages.indexOf(code)])
 assert.equal(await evaluate(query(select)+'.value'),code)
 assert.equal(await evaluate('document.title'),titles[languages.indexOf(code)])
 assert(await evaluate('document.body.scrollWidth<=innerWidth'))
}
async function shot(name){
 const {data}=await cdp('Page.captureScreenshot',{format:'png'})
 await writeFile(new URL(name+'.png',output),Buffer.from(data,'base64'))
 assert(await evaluate('document.body.scrollWidth<=innerWidth'))
}
const tab=i=>click('nav button',i)
const field=(v)=>put('dialog textarea',v)
const submit=()=>click('dialog button:not([type=button])')
const action=(selector,i=0)=>click('[data-act='+selector+']',i)
async function checkType(selector,size,line,weight){
 const actual=await evaluate('((s)=>[s.fontSize,s.lineHeight,s.fontWeight])(getComputedStyle('+query(selector)+'))')
 assert.deepEqual(actual,[size+'px',line+'px',String(weight)],selector)
}
async function checkIcons(selector,files){
 const images='Array.from(document.querySelectorAll('+JSON.stringify(selector+' img')+'))'
 await until(images+'.every(img=>img.complete&&img.naturalWidth>0)')
 assert.deepEqual(await evaluate(images+'.map(img=>img.getAttribute("src"))'),files)
 assert(await evaluate(images+'.every(img=>img.matches(".agent-icon")&&img.alt===""&&getComputedStyle(img).objectFit==="contain"&&getComputedStyle(img.nextElementSibling).display==="none")'))
 assert(await evaluate('!document.querySelector("nav img, [onerror]")'))
}
try{
 const {targetId}=await cdp('Target.createTarget',{url:'about:blank'})
 sessionId=(await cdp('Target.attachToTarget',{targetId,flatten:true})).sessionId
 await cdp('Runtime.enable');await cdp('Page.enable')
 await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
 await cdp('Page.addScriptToEvaluateOnNewDocument',{source:
  'window.subscriptionCalls=0;window.unsubscribeCalls=0;'+
  'const fixture={async unsubscribe(){window.unsubscribeCalls++;return true},toJSON(){return {endpoint:"https://push.example.invalid/device",keys:{auth:"auth",p256dh:"key"}}}};'+
  'Object.defineProperty(ServiceWorkerRegistration.prototype,"pushManager",{get(){return {async getSubscription(){return fixture},async subscribe(options){if(!options.userVisibleOnly||options.applicationServerKey.length!==65)throw Error("invalid VAPID option");window.subscriptionCalls++;return fixture}}}})'})
 await cdp('Page.navigate',{url:origin+'/'})
 await until('!!document.querySelector("[name=code]")')
 await checkType('main h1',22,28,600)
 await checkType('.orbit p',13,18,400)
 await checkType('input[name=code]',16,24,400)
 await shot('pair')
 assert.equal(await evaluate('document.documentElement.lang'),'zh-CN')
 assert.deepEqual(await evaluate('Array.from(document.querySelector("[data-language]").options,o=>o.text)'),['简体中文','Français','English','日本語','한국어','Deutsch'])
 await put('input[name=code]','00009999')
 await put('input[name=device]','设置 <test>')
 for(const [i,code] of languages.entries()){
   await language(code)
   assert((await evaluate('document.querySelector(".orbit p").textContent')).includes(mobileSettings[i]),code)
   if(code==='fr')assert.equal(await evaluate('document.querySelector("main h1").innerText'),'Se connecter à Stars')
   assert.equal(await evaluate('document.querySelector("[name=code]").value'),'00009999')
   assert.equal(await evaluate('document.querySelector("[name=device]").value'),'设置 <test>')
   assert(!await evaluate('JSON.stringify(localStorage).includes("00009999")||!!document.querySelector("test")'))
 }
 assert.equal(await evaluate('document.querySelector("main h1").innerText'),'Mit Stars verbinden')
 await language('zh-CN')
 await put('input[name=device]','')
 await put('input[name=code]','00000000');await click('main button.primary')
 await until('document.body.innerText.includes("配对失败")')
 await put('input[name=code]','12345678');await click('main button.primary')
 await until('document.querySelectorAll("nav button").length===4')
 await cdp('Emulation.setDeviceMetricsOverride',{width:320,height:680,deviceScaleFactor:1,mobile:true})
 await action('settings')
 for(const [i,code] of languages.entries()){
   await language(code)
   assert.equal(await evaluate(query('nav button',1)+'.textContent'),botTabs[i])
   assert.equal(await evaluate(query('[data-event=plan] .badge')+'.textContent'),approvals[i])
   if(code==='en')assert.equal(await evaluate(query('[data-event=job] .body')+'.textContent'),'Reply sent. Waiting for results.')
   assert(await evaluate('document.querySelector("nav").scrollWidth<=innerWidth'),code)
   assert.equal(await evaluate('document.querySelector("nav button").offsetHeight'),51,code)
 }
 await language('zh-CN');await action('close')
 await cdp('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
 await checkIcons('main article',['agents/codex.png','agents/codex.png'])
 await checkType('article h2',17,24,600)
 await checkType('article .body',15,22,400)
 await checkType('nav button',11,15,500)
 assert(await evaluate('Array.from(document.querySelectorAll("article img")).every(img=>img.closest("[data-act=session]"))'))
 assert(await evaluate('document.querySelector("[data-event=native]").innerText.includes("<img src=x onerror=alert(1)>")'))
 await shot('feed')
 assert.equal(await evaluate('Array.from(document.querySelectorAll("article")).find(x=>x.innerText.includes("原生安全确认")).querySelectorAll("button").length'),0)
 await action('decision')
 assert.deepEqual(received.at(-1),{action:'approval',event:'plan',job:14,decision:'approve',text:''})
 await action('respond',0);await field('运行测试');await submit()
 assert.deepEqual(received.at(-1),{action:'reply',event:'waiting',session:7,text:'运行测试'})
 await action('respond',1);await field('测试机');await submit()
 assert.deepEqual(received.at(-1),{action:'answer',event:'question',job:10,text:'测试机'})
 await action('decision',2)
 assert.equal(received.at(-1).event,'approval')
 await tab(1);await checkIcons('main article',['agents/claude.svg'])
 assert.equal(await evaluate('document.querySelector("main h1").textContent'),botTabs[0])
 assert.equal(await evaluate('document.querySelector("[data-act=bot]").textContent'),'分配任务')
 await action('bot');await field('运行审查');await submit()
 assert.deepEqual(received.at(-1),{action:'bot',bot:1,project:5,text:'运行审查'})
 await tab(2);await checkIcons('main article',agentFiles)
 assert.equal(await evaluate('Array.from(document.querySelectorAll("main .tile svg")).filter(svg=>getComputedStyle(svg).display!=="none").length'),untrusted.length)
 assert(await evaluate('document.body.scrollWidth<=innerWidth'))
 await shot('sessions')
 // The host's status deliberately matches a UI key and must stay verbatim.
 const actionsBefore=received.length
 await action('settings');await language('en')
 assert.equal(await evaluate('document.querySelector("#sheet-title").innerText'),'Settings')
 assert.equal(await evaluate('document.querySelector("nav [aria-current]").innerText'),'Sessions')
 assert.equal(await evaluate('document.querySelector("main article .badge").innerText'),'等待输入')
 assert.equal(await evaluate('localStorage.getItem("stars.language")'),'en')
 assert.equal(actionsBefore,received.length)
 await action('close')
 await action('session')
 assert.equal(await evaluate('document.querySelector("#sheet-title").innerText'),'Session details')
 await checkIcons('dialog .tile',['agents/codex.png'])
 // Exercise a missing local image without attempting an untrusted URL.
 assert(await evaluate('(()=>{const tile=document.querySelector("dialog .tile");tile.querySelector("img").dispatchEvent(new Event("error"));return !tile.querySelector("img")&&getComputedStyle(tile.querySelector("svg")).display!=="none"})()'))
 await action('close');await action('diff');await until('!!document.querySelector("pre.diff")');await shot('diff')
 await checkType('pre.diff',12.5,19,400)
 await field('fix checkout');await submit()
 assert.equal(received.at(-1).action,'diff')
 await submit()
 assert.deepEqual(received.at(-1),{action:'commit',session:7,text:'fix checkout',revision:'checked-tree'})
 await tab(3);await checkIcons('main h3',['agents/codex.png'])
 await checkType('.metrics .number',24,30,600)
 assert.equal(await evaluate('getComputedStyle(document.querySelector(".metrics .number")).fontVariantNumeric'),'tabular-nums')
 await shot('activity');await action('profile');await put('dialog select','2');await submit()
 assert.deepEqual(received.at(-1),{action:'profile',profile:2})
 assert(!await evaluate('JSON.stringify(localStorage).includes("temporary-fixture")'))
 await until('!!navigator.serviceWorker.controller')
 const cached=await evaluate('(async()=>{const cache=await caches.open((await caches.keys()).find(key=>key.startsWith("stars-companion-")));return (await cache.keys()).map(r=>new URL(r.url).pathname)})()')
 assert.deepEqual(cached.filter(path=>path.startsWith('/agents/')).sort(),agentFiles.map(file=>'/'+file).sort())
 assert.deepEqual(cached.filter(path=>path.startsWith('/flags/')).sort(),flags.map(file=>'/'+file).sort())
 assert(cached.includes('/i18n.js'))
 assert(!cached.some(path=>path.startsWith('/api/')))
 // A disconnected origin must still serve the exact cached images via the
 // worker. Bypass the browser HTTP cache so it cannot mask a missing entry.
 iconsOffline=true
 const offline=await evaluate('Promise.all('+JSON.stringify([...agentFiles,...flags,'i18n.js'])+'.map(async path=>{const r=await fetch(path,{cache:"no-store"});return r.ok&&r.headers.get("Content-Type").startsWith(path==="i18n.js"?"text/javascript":"image/")&&(await r.blob()).size>0}))')
 iconsOffline=false
 assert(offline.every(Boolean))
 await cdp('Page.reload')
 await until('document.querySelectorAll("nav button").length===4')
 assert.equal(await evaluate('document.documentElement.lang'),'en')
 assert.equal(await evaluate('document.querySelector("[data-event=plan] h2").textContent'),feed[0].title)
 assert.equal(await evaluate('document.querySelector("[data-event=plan] [data-act=decision]").textContent'),'Approve')
 await action('settings');await language('zh-CN');await action('close')
 assert.equal(await evaluate('window.subscriptionCalls'),0)
 await action('settings');await action('push')
 await until('window.subscriptionCalls===1 && !document.querySelector("dialog").open')
 assert.deepEqual(received.at(-1),{action:'subscribe',subscription:{endpoint:'https://push.example.invalid/device',keys:{auth:'auth',p256dh:'key'}}})
 await action('settings');await action('push')
 await until('window.unsubscribeCalls===1 && !document.querySelector("dialog").open')
 assert.equal(received.at(-1).action,'unsubscribe')
 await evaluate('window.starsFocus("plan")')
 await until('document.querySelector("#sheet-title").innerText==="会话详情"')
 await action('close')
 await action('hosts');await action('unpair');await submit()
 await until('!!document.querySelector("[name=code]")')
 assert(!paired)
 await cdp('Page.addScriptToEvaluateOnNewDocument',{source:
  'window.Stars={postMessage(raw){const {id,kind,host,payload}=JSON.parse(raw);if(kind==="language")window.savedLanguage=payload.language;const answer=kind==="hosts"?{origins:["https://alpha.example.invalid","https://beta.example.invalid"],enabled:true,language:"ja"}:kind==="voice"?{text:"语音草稿"}:{...'+JSON.stringify(state)+',host};if(kind==="state")answer.feed=[];setTimeout(()=>window.starsResult(id,answer,null),1)}}'})
 await cdp('Page.reload')
 await until('document.querySelectorAll(".chips button").length===3')
 await click('.chips button',2);await tab(2)
 assert.equal(await evaluate('document.documentElement.lang'),'ja')
 await action('settings');await language('ko');await action('close')
 assert.equal(await evaluate('window.savedLanguage'),'ko')
 assert.equal(await evaluate('localStorage.getItem("stars.language")'),'zh-CN')
 await checkIcons('main article',agentFiles)
 assert(await evaluate('document.querySelector("article").innerText.includes("beta.example.invalid")'))
 await action('reply');await action('voice')
 await until('document.querySelector("textarea")?.value==="语音草稿"')
 assert.equal(received.at(-1).action,'unpair')
 assert.deepEqual(failures,[])
 console.log('PASS • 6 languages, form and session preservation, language isolation, pairing, SW cache, '+agentFiles.length+' local agent icons, fallback, XSS, opt-in push, 4 tabs, approval targets, replies, draft voice, Bot, reviewed commit, profile, unpair, native multi-host')
}finally{
 proc.kill('SIGTERM')
 if(proc.exitCode===null)await Promise.race([once(proc,'exit'),wait(1200)])
 server.close()
 await rm(dir,{recursive:true,force:true,maxRetries:3})
}
