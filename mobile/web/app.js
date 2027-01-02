'use strict'
;(()=>{
const $=id=>document.getElementById(id)
const native=!!(window.Stars?.postMessage || window.webkit?.messageHandlers?.stars)
const sheet=$('sheet'), contents=$('contents'), main=$('main')
const pending=new Map(), hosts=new Map(), snapshots=new Map(), errors=new Map()
let previousView='',activeVoice,seq=0, tab='Feed', filter='', busy=false, polling=false, notifications=false, install, registration, toastTimer
const e=x=>String(x??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]))
const {languages,resolveLanguage,translate}=StarsLocale
let language=languages[0].code
const t=(key,...values)=>translate(language,key,...values)
function applyLanguage(code){
 language=resolveLanguage(code).code
 document.documentElement.lang=language
 document.title=t('Stars 移动端')
 $('nav').setAttribute('aria-label',t('主导航'))
 const loading=$('loading')
 if(loading)loading.textContent=t('正在连接工作台…')
}
function languagePicker(){
 const selected=resolveLanguage(language)
 const options=languages.map(item=>'<option value="'+item.code+'" lang="'+item.code+'" '+(item===selected?'selected':'')+'>'+e(item.name)+'</option>').join('')
 return '<label class="language"><span>'+t('语言')+'</span><span class="language-control"><img alt="" src="'+selected.flag+'"><select data-language>'+options+'</select>'+icon('down')+'</span></label>'
}
async function changeLanguage(select){
 const next=resolveLanguage(select.value).code
 if(next===language)return
 const settings=contents.contains(select)
 applyLanguage(next)
 render()
 if(settings)showSettings()
 document.querySelector('[data-language]')?.focus({preventScroll:true})
 try{
   if(native)await bridge('language','',{language})
   else{
     localStorage.setItem('stars.language',language)
     await vault('save',language,'language')
   }
 }catch{failure(Error(t('无法保存语言偏好')))}
}
document.addEventListener('change',event=>{
 if(event.target.matches('select[data-language]'))changeLanguage(event.target)
})
const icons={
 Feed:'M3 5h18M3 12h10M3 19h7M16 18l2 2 4-6',
 Bots:'M12 3v3m-8 4q0-4 4-4h8q4 0 4 4v6q0 4-4 4H8q-4 0-4-4zM2 12v3m20-3v3M9 12v2m6-2v2',
 Sessions:'M4 4h16v16H4zM8 9l3 3-3 3m5 0h3',
 Activity:'M2 12h5l3-8 4 16 3-8h5',
 arrow:'M9 6l6 6-6 6',down:'M6 9l6 6 6-6',close:'M6 6l12 12M6 18L18 6',
 add:'M5 12h14M12 5v14',check:'M4 12l5 5L20 6',
 diff:'M4 7h6M7 4v6M14 17h6M5 20L19 4',
 refresh:'M20 9a8 8 0 1 0 0 6M20 4v5h-5',
 shield:'M12 3L4 6v6q0 6 8 10 8-4 8-10V6zM9 12l2 2 4-4',
 mic:'M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v4',
 bell:'M4 17h16l-2-4V9a6 6 0 0 0-12 0v4zM10 20q2 3 4 0',
 send:'M3 4l18 8-18 8 4-8zM7 12h9',branch:'M6 4v12M8 16q9-1 9-8M3 19a3 3 0 1 0 6 0 3 3 0 1 0-6 0M14 5a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
 host:'M3 4h18v12H3zM12 16v4M7 20h10',message:'M4 4h16v13H9l-5 4zM8 9h8M8 13h4',
}
// Agent IDs are untrusted host data. Only exact matches can select a file.
const agentImages=new Map([
 ['agy','agents/agy.png'],['codex','agents/codex.png'],['claude','agents/claude.svg'],
 ['kimi','agents/kimi.png'],['grok','agents/grok.svg'],['mcode','agents/mcode.png'],
 ['zcode','agents/zcode.png'],['qoder','agents/qoder.png'],['traecli','agents/traecli.svg'],['pi','agents/pi.svg'],
 ['opencode','agents/opencode.svg'],['cursor-agent','agents/cursor-agent.svg'],
 ['qwen','agents/qwen.png'],['dsh','agents/dsh.svg']
])
function icon(name,agent){
 const fallback='<svg aria-hidden="true" viewBox="0 0 24 24"><path d="'+icons[name]+'"/></svg>'
 const src=agentImages.get(agent)
 return src?'<img class="agent-icon" src="'+src+'" alt="" draggable="false">'+fallback:fallback
}
// Reveal the adjacent fallback if a local file is missing or cannot be decoded.
document.addEventListener('error',event=>{
 if(event.target.matches?.('img.agent-icon'))event.target.remove()
},true)
function button(action,label,glyph='',data={},style='',agent){
 return '<button type="button" class="'+style+'" data-act="'+action+'" data-value="'+e(JSON.stringify(data))+'" aria-label="'+e(label)+'">'+(glyph?icon(glyph,agent):'')+(style.includes('icon')?'':e(label))+'</button>'
}
const badge=(s,color='blue')=>'<span class="badge '+color+'">'+e(s)+'</span>'
const small=s=>'<span class="sub">'+e(s)+'</span>'
const empty=(name,title,text)=>'<section class="empty"><div class="tile">'+icon(name)+'</div><h2>'+e(title)+'</h2><p>'+e(text)+'</p></section>'
const change=v=>'<span class="mono"><span class="green">+'+e(v.added??0)+'</span> <span class="red">−'+e(v.deleted??0)+'</span></span>'
const count=n=>Number(n||0).toLocaleString(language)
const need=['gate','question','approval','waiting','native']
const eventKinds=new Map([['native','需在终端核对'],['gate','人工审批'],['question','待答复'],['approval','待审批'],['waiting','等待输入'],['done','已完成'],['bot','任务助手']])
const eventKind=kind=>eventKinds.has(kind)?t(eventKinds.get(kind)):null
const tabLabels={Feed:'动态',Bots:'任务助手',Sessions:'会话',Activity:'用量'}
const name=host=>snapshots.get(host)?.host||new URL(host).host
function tapTime(unix){
 if(!Number.isFinite(unix)||unix<=0)return ''
 const t=new Date(unix*1000)
 return Number.isNaN(t.getTime())?'':t.toLocaleString(language,{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false})
}
function toast(text){
 clearTimeout(toastTimer)
 $('notice').textContent=text;toastTimer=setTimeout(()=>$('notice').textContent='',3600)
}
function failure(err){
 const title=err?.message||t('请求失败，请检查主机状态')
 const area=sheet.open?contents:main
 area.querySelector('.alert')?.remove()
 const node=document.createElement('div'); node.className='alert';node.textContent=title; node.role='alert'
 if(sheet.open) contents.firstElementChild.after(node)
 else area.prepend(node)
 node.scrollIntoView({block:'nearest'})
}
// Only native shells own their bearer. Replies are delivered as data, never source text.
window.starsResult=(id,json,error)=>{
 const call=pending.get(id);if(!call)return
 pending.delete(id);clearTimeout(call.timer)
 if(error)call.reject(new Error(error));else call.resolve(json)
}
function bridge(kind,host,payload={}){
 return new Promise((resolve,reject)=>{
   const id=++seq
   const timer=setTimeout(()=>window.starsResult(id,null,t('请求超时，请刷新后核对状态')),kind==='voice'?65000:30000)
   pending.set(id,{resolve,reject,timer})
   const body=JSON.stringify({id,kind,host,payload})
   if(window.Stars) window.Stars.postMessage(body)
   else window.webkit.messageHandlers.stars.postMessage(body)
 })
}
const utf8=new TextEncoder()
let dbPromise
async function vault(mode,value,key='pair'){
 dbPromise??=new Promise((resolve,reject)=>{
   const db=indexedDB.open('stars.v1',1)
   db.onupgradeneeded=()=>db.result.createObjectStore('device')
   db.onsuccess=()=>resolve(db.result)
   db.onerror=()=>reject(db.error)
 })
 const db=await dbPromise
 return new Promise((resolve,reject)=>{
   const tx=db.transaction('device',mode==='get'?'readonly':'readwrite'),store=tx.objectStore('device')
   const q=mode==='get'?store.get(key):mode==='save'?store.put(value,key):store.delete(key)
   tx.oncomplete=()=>resolve(q.result);tx.onabort=()=>reject(tx.error)
 })
}
async function api(kind,host,payload={}){
 if(native)return bridge(kind,host,payload)
 if(host!==location.origin || !window.isSecureContext)throw Error(t('请通过主机的 HTTPS 地址打开 Stars 移动端'))
 if(kind==='forget'){await vault('forget');return}
 const headers={'Accept':'application/json'}
 if(kind!=='pair'){
   const item=await vault('get')
   if(!item)throw Error(t('请重新配对'))
   const token=await crypto.subtle.decrypt({name:'AES-GCM',iv:item.iv},item.key,item.data)
   headers.Authorization='Bearer '+new TextDecoder().decode(token)
 }
 const options={method:'GET',headers,credentials:'omit',cache:'no-store',redirect:'error'}
 if(kind!=='state'){options.method='POST';headers['Content-Type']='application/json';options.body=JSON.stringify(payload)}
 const controller=new AbortController(),timer=setTimeout(()=>controller.abort(),20000)
 try{
   const response=await fetch('/api/'+kind,{...options,signal:controller.signal})
   const data=await response.json()
   if(!response.ok||data.error||data.ok===false)throw Error(data.error||t('请求被拒绝'))
   if(kind==='pair'){
     if(!data.token)throw Error(t('缺少设备凭据'))
     const key=await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt'])
     const iv=crypto.getRandomValues(new Uint8Array(12))
     const encrypted=await crypto.subtle.encrypt({name:'AES-GCM',iv},key,utf8.encode(data.token))
     await vault('save',{key,iv,data:encrypted})
     return {host:data.host}
   }
   return data
 }finally{clearTimeout(timer)}
}
// Register only after a user gesture. The host never receives push keys
// unless the user explicitly opts in on this particular browser.
function applicationKey(value){
 if(typeof value!=='string'||!(/^[a-zA-Z0-9_-]+={0,2}$/).test(value))throw Error(t('主机推送公钥格式错误'))
 const raw=atob(value.replace(/-/g,'+').replace(/_/g,'/'))
 if(raw.length!==65||raw.charCodeAt(0)!==4)throw Error(t('主机推送公钥格式错误'))
 return Uint8Array.from(raw,c=>c.charCodeAt(0))
}
async function removePush(){
 if(native||!registration?.pushManager)return
 const current=await registration.pushManager.getSubscription()
 if(current)await current.unsubscribe()
}
async function configurePush(enabled){
 if(native)return
 const current=snapshots.get(location.origin)
 if(!current)throw Error(t('主机当前离线'))
 if(enabled){
   if(!registration?.pushManager||!window.Notification)throw Error(t('当前浏览器不支持推送，请从主屏幕打开'))
   const key=applicationKey(current.pushKey)
   if(Notification.permission==='denied')throw Error(t('请在系统设置中允许通知'))
   const subscription=await registration.pushManager.subscribe({userVisibleOnly:true,applicationServerKey:key})
   try{
     await api('action',location.origin,{action:'subscribe',subscription:subscription.toJSON()})
   }catch(err){
     if(!current.pushEnabled)await subscription.unsubscribe().catch(()=>{})
     throw err
   }
 }else{
   await api('action',location.origin,{action:'unsubscribe'})
   await removePush()
 }
 current.pushEnabled=enabled
 sheet.close()
 toast(enabled?t('即时推送已开启'):t('即时推送已关闭'))
 await refresh()
}
function pushPanel(){
 const current=snapshots.get(location.origin)
 if(native||!current||(!current.pushKey&&!current.pushEnabled))return ''
 const enabled=!!current.pushEnabled
 return '<div class="line"></div><h3>'+t('即时推送')+'</h3><p>'+t('通过浏览器推送服务接收任务与审批提醒。开启后会向此主机保存当前浏览器的订阅地址和公钥。通知不含代码正文。')+'</p>'+
 button('push',enabled?t('关闭即时推送'):t('开启即时推送'),'bell',{enable:!enabled},enabled?'red':'primary')
}
async function notify(state){
 if(native||!notifications||!registration||window.Notification?.permission!=='granted')return
 const list=(state.feed||[]).filter(v=>v.kind!=='bot')
 const old=await vault('get',null,'seen')
 const ids=list.map(item=>item.kind+':'+item.id)
 await vault('save',ids,'seen')
 if(!old)return
 const fresh=list.filter((_,i)=>!old.includes(ids[i]))
 if(fresh.length) await registration.showNotification('Stars · '+(eventKind(fresh[0].kind)||t('新动态')),{body:t('点按查看工作台更新'),tag:'stars-'+fresh[0].id,data:{id:fresh[0].id},icon:'./icon-192.png'})
}
async function refresh(){
 if(polling)return
 polling=true
 await Promise.all([...hosts.keys()].map(async host=>{
   const generation=hosts.get(host)
   try{
     const state=await api('state',host)
     if(!Array.isArray(state.sessions)||!Array.isArray(state.feed))throw Error(t('工作台返回了未知格式'))
     if(generation!==hosts.get(host))return
     snapshots.set(host,state);errors.delete(host)
     notify(state).catch(()=>{})
   }catch(error){
     if(generation!==hosts.get(host))return
     errors.set(host,error.message||t('连接中断')); snapshots.delete(host)
   }
 }))
 polling=false
 if(hosts.size)render()
}
function pairForm(){
 return '<form data-form="pair">'+(native?'<label>'+t('Stars 远程服务器')+'<input required type="url" name="origin" inputmode="url" placeholder="https://stars.example.com" autocapitalize="off" spellcheck="false"></label>':'<div class="row">'+icon('host')+e(location.host)+'</div>')+
 '<label>'+t('一次性配对码')+'<input required type="text" name="code" inputmode="numeric" pattern="[0-9]{8}" maxlength="8" autocomplete="one-time-code" placeholder="'+t('8 位数字')+'"></label>'+
 '<label>'+t('设备名称')+'<input name="device" maxlength="48" placeholder="'+t('例如，我的手机')+'" autocomplete="off"></label><button class="primary">'+icon('shield')+t('配对工作台')+'</button></form>'
}
function connect(){
 previousView=''
 $('nav').hidden=true
 $('top').innerHTML=languagePicker()
 // Reuse the input nodes so secrets never enter the HTML or storage.
 const inputs=[...main.querySelectorAll('form[data-form="pair"] input')]
 main.innerHTML='<div class="pair"><div class="orbit"><img src="icon.svg" alt=""><h1>'+t('连接 Stars')+'</h1><p>'+t('在桌面端「设置 → 移动端连接」中生成配对码，或在服务器上运行 stars pair。')+'</p></div><section class="card">'+pairForm()+'</section></div>'
 for(const input of inputs){
   const replacement=main.querySelector('form').elements.namedItem(input.name)
   if(replacement){
     input.placeholder=replacement.placeholder
     replacement.replaceWith(input)
   }
 }
}
const rows=type=>[...snapshots].filter(([host])=>!filter||filter===host).flatMap(([host,state])=>(state[type]||[]).map(v=>({host,state,v})))
const profile=(s,id)=>s.profiles?.find(p=>p.id===id)?.label||'#'+id
const title=(head,sub,action='')=>'<div class="heading"><div><h1>'+e(head)+'</h1>'+small(sub)+'</div>'+action+'</div>'
function feedCard({host,state,v},history=false){
 const urgent=need.includes(v.kind)&&!history
 const running=v.kind==='bot'&&v.status==='running'
 const detail=running&&v.text==='已提交回复，等待执行结果'?t('已提交回复，等待执行结果'):
   running&&v.text==='已完成原生确认，等待执行结果'?t('已完成原生确认，等待执行结果'):v.text
 const ref={host,id:v.id}
 const session=state.sessions.find(s=>s.id===v.session)
 let actions=''
 if(urgent&&['gate','approval'].includes(v.kind)){
   actions+=button('decision',t('批准'),'check',{...ref,decision:'approve'},'primary fill')
   actions+=button('decision',t('驳回'),'close',{...ref,decision:'reject'},'fill')
 }
 if(urgent&&!['approval','native'].includes(v.kind))actions+=button('respond',v.kind==='gate'?t('补充指示'):t('回复'),'message',ref,'fill')
 return '<article data-event="'+e(v.id)+'" class="card '+(urgent?'gate':'')+'"><div class="row">'+badge(eventKind(v.kind)||v.kind,urgent?'gold':v.kind==='done'?'green':'blue')+
 '<div class="fill ellipsis sub">'+e(name(host))+'</div>'+change(v)+'</div><h2>'+e(v.title)+'</h2>'+(detail?'<p class="body">'+e(detail)+'</p>':'')+
 (v.time?small(tapTime(v.time)):'')+
 (v.instructions?'<div class="warning">'+t('补充指示')+' · '+e(v.instructions)+'</div>':'')+
 (v.decision==='rejected'?small(t('已驳回，当前任务处于挂起状态')):'')+
 (v.kind==='native'?'<p class="warning">'+t('请在原终端核对并处理安全确认。')+'</p>':session?'<div class="row wrap">'+button('session',session.agent+' · #'+v.session,'Sessions',{host,id:v.session},'ghost',session.agent)+
 button('diff',t('变更'),'diff',{host,id:v.session},'ghost')+'</div>':'')+
 (actions?'<div class="row wrap">'+actions+'</div>':'')+'</article>'
}
function sessionCard(host,s,v,detail=false){
 const ref={host,id:v.id}
 const locked=s.feed.some(item=>item.session===v.id&&['gate','native','approval','question'].includes(item.kind))
 const status=badge(v.status,v.live?'green':'')
 return '<article class="card"><div class="row"><div class="tile">'+icon('Sessions',v.agent)+'</div><div class="fill"><h3>'+e(v.agent)+' · #'+e(v.id)+'</h3>'+small(name(host)+' · '+profile(s,v.profile))+'</div>'+status+'</div>'+
 '<strong>'+e(v.project)+'</strong>'+(v.summary?'<p class="body">'+e(v.summary)+'</p>':'')+
 '<div class="row wrap">'+small(count(v.tokens)+' tokens'+(v.cost==null?'':' · $'+Number(v.cost).toFixed(3)))+'<span class="fill"></span>'+change(v)+'</div><div class="row wrap">'+
 button('diff',t('变更'),'diff',ref,'fill')+(detail?'':button('session',t('详情'),'Sessions',ref,'fill'))+
 (v.live&&v.agent!=='shell'&&!locked?button('reply',t('回复'),'message',ref,'primary fill'):'')+'</div></article>'
}
function botCard({host,v}){
 const state=snapshots.get(host)
 const project=state.projects.find(p=>p.id===v.project)
 const label=project?project.name+' · '+t('项目 Bot'):v.name
 return '<article class="card"><div class="row"><div class="tile gold">'+icon('Bots',v.agent)+'</div><div class="fill"><h2>'+e(label)+'</h2>'+small(name(host)+' · '+state.workspace.name+' · '+v.agent)+'</div>'+badge(v.enabled?t('已启用'):t('暂停'),v.enabled?'green':'')+'</div>'+
 (v.enabled?button('bot',t('分配任务'),'send',{host,id:v.id},'primary full'):'')+'</article>'
}
function meter(label,value){
 if(value==null)return ''
 const n=Math.max(0,Number(value))
 return '<div class="progress"><div class="row">'+small(label)+'<span class="fill"></span><span class="mono">'+n.toFixed(1)+'%</span></div><progress max="100" class="'+(n>=90?'red':n>=70?'gold':'blue')+'" value="'+n+'"></progress></div>'
}
function activity(){
 const sessions=rows('sessions').map(x=>x.v)
 const costs=sessions.filter(v=>v.cost!=null)
 const cell=(text,label)=>'<div class="cell">'+small(label)+'<div class="number">'+text+'</div></div>'
 let body=title(t(tabLabels.Activity),t('已连接会话 · 累计上报'))+'<section class="metrics">'+cell(count(sessions.reduce((a,x)=>a+x.tokens,0)),'Tokens')+
 cell(costs.length?'$'+costs.reduce((a,x)=>a+x.cost,0).toFixed(2):'—',t('已统计费用'))+'</section>'
 for(const [host,state] of snapshots){
   if(filter&&host!==filter)continue
   body+='<section class="card"><div class="row"><strong class="fill">'+e(name(host))+'</strong>'+button('profile',profile(state,state.profile),'down',{host})+'</div>'
   for(const q of state.quota||[])body+='<div class="line"></div><h3 class="row">'+icon('Sessions',q.agent)+'<span>'+e(q.agent)+' · '+e(profile(state,q.profile))+'</span></h3>'+meter(t('5 小时'),q.five)+meter(t('7 天'),q.week)
   if(!state.quota?.length)body+=small(t('暂无已上报的配额'))
   body+='</section>'
 }
 const list=rows('activity')
 return body+'<h2>'+t('历史动态')+'</h2>'+(list.length?list.map(item=>feedCard(item,true)).join(''):small(t('暂无历史记录')))
}
function render(){
 if(!hosts.size){connect();return}
 const feed=rows('feed').sort((a,b)=>Number(need.includes(b.v.kind))-Number(need.includes(a.v.kind)))
 const urgent=feed.filter(item=>need.includes(item.v.kind)).length
 const online=hosts.size-errors.size
 const top='<div class="brand"><img src="icon.svg" alt="">Stars</div><span class="fill"></span>'+
 '<button type="button" class="host" data-act="hosts"><span class="dot '+(online?'green':'red')+'"></span><span class="ellipsis">'+
 e(hosts.size===1?name(hosts.keys().next().value):t('在线 {0}/{1}',online,hosts.size))+'</span>'+icon('down')+'</button>'+
 button('refresh',t('刷新'),'refresh',{},'icon ghost')+button('settings',t('设置'),'bell',{},notifications?'icon ghost gold':'icon ghost')
 if($('top').innerHTML!==top)$('top').innerHTML=top
 $('nav').hidden=false
 $('nav').innerHTML=['Feed','Bots','Sessions','Activity'].map(key=>'<button data-act="tab" data-value="'+e(JSON.stringify(key))+'" '+(key===tab?'aria-current="page"':'')+'>' +icon(key)+e(t(tabLabels[key]))+(key==='Feed'&&urgent?'<span class="dot"></span>':'')+'</button>').join('')
 let html=''
 if(hosts.size>1)html='<div class="chips">'+['',...hosts.keys()].map(host=>button('filter',host?name(host):t('全部主机'),'',host,host===filter?'selected':'')).join('')+'</div>'
 for(const [host,msg] of errors)if(!filter||host===filter)html+='<div class="alert">'+e(name(host)+' · '+msg)+'</div>'
 if(tab==='Feed')html+=title(t(tabLabels.Feed),urgent?t('待办请求 {0}',urgent):t('动态与审批'))+(feed.length?feed.map(item=>feedCard(item)).join(''):empty('check',t('暂无新动态'),t('审批请求和任务结果会显示在这里。')))
 if(tab==='Sessions'){
   const list=rows('sessions').sort((a,b)=>Number(b.v.live)-Number(a.v.live))
   html+=title(t(tabLabels.Sessions),t('在线会话 {0}',list.filter(x=>x.v.live).length))+(list.length?list.map(x=>sessionCard(x.host,x.state,x.v)).join(''):empty('Sessions',t('没有会话'),t('在工作台打开项目并启动 Agent。')))
 }
 if(tab==='Bots'){const list=rows('bots');html+=title(t(tabLabels.Bots),t('选择助手并分配任务'))+(list.length?list.map(botCard).join(''):empty('Bots',t('暂无任务助手'),t('在桌面端的「任务助手」中创建助手。')))}
 if(tab==='Activity')html+=activity()
 if(previousView!==html){main.innerHTML=html;previousView=html}
}
let submitAction
function modal(head,html,submit){
 submitAction=submit
 contents.innerHTML='<div class="dialog-head"><h2 id="sheet-title" class="fill">'+e(head)+'</h2>'+button('close',t('关闭'),'close',{},'icon ghost')+'</div>'+html
 if(!sheet.open)sheet.showModal()
 sheet.scrollTop=0
}
function composer(head,html,label,confirm,optional=false){
 modal(head,html+'<form><label>'+(optional?t('补充说明（可选）'):t('内容'))+'<textarea name="message" maxlength="4000" '+(optional?'':'required')+' placeholder="'+t('输入文字或使用语音')+'"></textarea></label>'+
 '<div class="row">'+button('voice',t('语音'),'mic')+'<button class="primary fill">'+icon('send')+e(label)+'</button></div><small>'+t('语音由系统识别服务处理，可能联网。转写后请检查并确认发送。')+'</small></form>',async form=>{
   const text=form.get('message').trim()
   if(!optional&&!text)throw Error(t('请填写内容'))
   await confirm(text)
 })
}
async function speech(){
 const target=contents.querySelector('textarea')
 const control=contents.querySelector('[data-act="voice"]')
 activeVoice={stop:()=>{if(window.webkit?.messageHandlers?.stars)bridge('cancelVoice','').catch(()=>{})}}
 control.textContent=t('正在听…')
 try{
   const text=native?(await bridge('voice','')).text:await new Promise((resolve,reject)=>{
     const Speech=window.SpeechRecognition||window.webkitSpeechRecognition
     if(!Speech)return reject(Error(t('此浏览器不支持语音识别，可使用系统键盘听写')))
     const recorder=new Speech()
     activeVoice.stop=()=>recorder.abort()
     recorder.lang=language
     recorder.onresult=ev=>resolve(ev.results[0][0].transcript)
     recorder.onerror=()=>reject(Error(t('无法识别语音，请检查麦克风权限')))
     recorder.onend=()=>reject(Error(t('未检测到语音')))
     recorder.start()
   })
   if(target.isConnected)target.value=(target.value+text).slice(0,4000)
 }finally{activeVoice=null;control.innerHTML=icon('mic')+t('语音')}
}
async function perform(host,payload){
 if(!hosts.has(host))throw Error(t('主机已解除配对'))
 const result=await api('action',host,payload)
 if(sheet.open)sheet.close()
 toast(result.message||t('工作台已接收'))
 await refresh()
}
function hostPage(){
 let body=''
 for(const [host] of hosts){
   body+='<section class="card"><div class="row"><span class="dot '+(errors.has(host)?'red':'green')+'"></span><strong>'+e(name(host))+'</strong></div>'+small(host)+
    '<div class="row">'+button('repair',t('重新配对'),'refresh',{host},'fill')+button('unpair',t('解除配对'),'',{host},'red fill')+'</div></section>'
 }
 if(native)body+=button('addHost',t('添加主机'),'add',{},'primary')
 else body+=small(t('要配对其他主机，请打开对应 Stars 远程服务器的 HTTPS 地址。'))
 modal(t('我的主机'),body)
}
async function pair(form){
 let host=location.origin
 if(native){
   const url=new URL(form.get('origin'))
   if(url.protocol!=='https:'||url.username||url.password||url.pathname!=='/'||url.search||url.hash)throw Error(t('请填写完整的 HTTPS 主机根地址'))
   host=url.origin
 }
 const code=form.get('code').trim()
 if(!/^\d{8}$/.test(code))throw Error(t('请输入 8 位数字'))
 await api('pair',host,{code,name:form.get('device').trim()||t('Stars 移动端')})
 hosts.set(host,Symbol());filter='';tab='Feed';previousView=''
 if(sheet.open)sheet.close()
 await refresh()
}
function eventCommand(v,decision,text){
 if(v.run!=null&&v.task)return {action:'gate',run:v.run,task:v.task,decision:decision||'revise',text}
 if(v.kind==='approval')return {action:'approval',job:v.job,decision:decision||'approve',text}
 if(v.kind==='question'&&v.job!=null)return {action:'answer',job:v.job,text}
 if(v.session!=null)return {action:'reply',session:v.session,text}
 throw Error(t('此事件没有可用的回复通道'))
}
function showSettings(){
   return modal(t('设置'),languagePicker()+'<h3>'+t('通知与安装')+'</h3><p>'+t('任务结束、审批或等待答复时显示本机通知。')+' '+(native?t('后台检查频率由系统决定。'):t('网页需要保持运行，后台标签页可能暂停。'))+'</p>'+
     button('alerts',notifications?t('关闭本机提醒'):t('开启本机提醒'),'bell',{},'primary')+pushPanel()+
     (!native?(install?button('install',t('安装 Stars 移动端'),'add'):'<p class="sub">'+t('在浏览器菜单选择安装应用，或从分享菜单添加到主屏幕。')+'</p>'):''))
}
async function act(action,data){
 const {host,id,decision}=data||{}
 const state=snapshots.get(host)
 if(action==='close'){sheet.close();return}
 if(action==='tab'){tab=data;render();scrollTo(0,0);return}
 if(action==='filter'){filter=data;render();return}
 if(action==='refresh'){await refresh();return}
 if(action==='hosts')return hostPage()
 if(action==='addHost'||action==='repair'){
   modal(t('配对工作台'),pairForm(),pair)
   if(native&&host)contents.querySelector('[name=origin]').value=host
   return
 }
 if(action==='unpair'||action==='forget'){
   const local=action==='forget'
   return modal(local?t('仅清除本机凭据？'):t('解除配对？'),'<p>'+e(host)+'</p><p class="warning">'+(local?t('服务端仍保留授权，请在主机撤销这台设备。'):t('将请求主机撤销这台设备的授权。'))+'</p><form><button class="red">'+(local?t('清除凭据'):t('确认解除'))+'</button></form>'+
    (!local?button('forget',t('主机不可达，仅在本机清除'),'',{host},'ghost'):''),async()=>{
     if(!local)await api('action',host,{action:'unpair'})
     await api('forget',host)
     hosts.delete(host);snapshots.delete(host);errors.delete(host);filter=''
     if(!native){await vault('forget',null,'seen');await removePush().catch(()=>{})}
     sheet.close();render()
   })
 }
 if(action==='push')return configurePush(data.enable)
 if(action==='settings')return showSettings()
 if(action==='install'){await install.prompt();install=null;sheet.close();return}
 if(action==='alerts'){
   if(native)await bridge('alerts','',{enabled:!notifications})
   else if(!notifications){
     if(!window.Notification||!registration)throw Error(t('当前环境不支持通知，请从主屏幕打开'))
     if(await Notification.requestPermission()!=='granted')throw Error(t('请在系统设置中允许通知'))
   }
   notifications=!notifications
   if(!native){
     localStorage.setItem('alerts',String(notifications))
     await vault('save',notifications,'alerts')
     await vault('forget',null,'seen')
     if(registration?.periodicSync){
       if(notifications) await registration.periodicSync.register('stars-feed',{minInterval:900000}).catch(()=>{})
       else await registration.periodicSync.unregister('stars-feed').catch(()=>{})
     }
   }
   sheet.close();render();toast(notifications?t('已开启提醒'):t('已关闭提醒'));return
 }
 if(action==='voice')return speech()
 if(!state)throw Error(t('主机当前离线，请重试'))
 const session=state.sessions.find(s=>s.id===id)
 const event=state.feed.find(v=>v.id===id)
 if(action==='session'&&session){
   return modal(t('会话详情'),sessionCard(host,state,session,true)+state.feed.filter(v=>v.session===id).map(v=>feedCard({host,state,v})).join(''))
 }
 if(action==='bot'){
   const bot=state.bots.find(b=>b.id===id&&b.enabled)
   if(!bot)throw Error(t('此助手已停用'))
   const projects=state.projects.filter(p=>!bot.project||p.id===bot.project)
   if(!projects.length)throw Error(t('请先在桌面端添加项目'))
   const select='<label>'+e(state.workspace.name)+'<select id="task-project">'+projects.map(p=>'<option value="'+p.id+'">'+e(p.name)+'</option>').join('')+'</select></label>'
   return composer(t('分配任务'),small(name(host)+' · '+bot.name)+select,t('发送给助手'),text=>perform(host,{action:'bot',bot:id,project:Number(contents.querySelector('#task-project').value),text}))
 }
 if(action==='reply'&&session){
   return composer(t('回复会话'),small(name(host)+' · '+session.agent+' #'+id),t('发送'),text=>perform(host,{action:'reply',session:id,text}))
 }
 if(action==='decision'||action==='respond'){
   if(!event)throw Error(t('该请求已处理'))
   const context=small(name(host))+'<h3>'+e(event.title)+'</h3><p>'+e(event.text)+'</p>'
   const confirm=async text=>{
     const latest=snapshots.get(host)?.feed.find(v=>v.id===id)
     if(!latest||latest.kind!==event.kind||event.text!==latest.text)throw Error(t('请求已更改，请返回动态刷新'))
     await perform(host,{...eventCommand(event,decision,text),event:event.id})
   }
   if(decision==='approve')return confirm('')
   if(decision==='reject')return composer(t('驳回请求'),context,t('确认驳回'),confirm,true)
   return composer(event.kind==='gate'?t('补充指示'):t('回复请求'),context,event.kind==='gate'?t('保存指示'):event.kind==='approval'?t('回复并批准'):t('发送答复'),confirm)
 }
 if(action==='profile'){
   return modal(t('切换默认账号'),small(name(host)+' · '+t('仅影响后续启动'))+'<form><label>'+t('账号')+'<select name="profile">'+state.profiles.map(p=>'<option value="'+e(p.id)+'" '+(p.id===state.profile?'selected':'')+'>'+e(p.label)+'</option>').join('')+'</select></label><button class="primary">'+t('确认切换')+'</button></form>',f=>perform(host,{action:'profile',profile:Number(f.get('profile'))}))
 }
 if(action==='diff'&&session){
   const result=await api('action',host,{action:'diff',session:id})
   const patch=String(result.diff||'')
   const info=small(name(host)+' · '+session.project)+'<div class="row">'+icon('branch')+'<strong class="fill">'+e(result.branch)+'</strong>'+change(result)+'</div>'
   if(!patch)return modal(t('暂存区 Diff'),info+small(t('暂存区没有可提交的变更')))
   const markup=patch.split('\n').map(line=>'<span class="'+(line.startsWith('+')?'green':line.startsWith('-')?'red':line.startsWith('@@')?'blue':'')+'">'+(e(line)||' ')+'</span>').join('')
   return composer(t('暂存区 Diff'),info+'<pre class="diff">'+markup+'</pre><p class="warning">'+t('核对所有暂存更改，在下方填写 Git 提交说明。')+'</p>',t('检查提交'),text=>
     modal(t('确认 Git Commit'),info+'<p>'+e(text)+'</p><form><button class="primary">'+t('确认提交暂存区')+'</button></form>',()=>{
       if(!result.revision)throw Error(t('缺少变更版本，请重新加载'))
       return perform(host,{action:'commit',session:id,revision:result.revision,text})
     }))
 }
 throw Error(t('内容已更新，请刷新'))
}
async function guarded(fn){
 if(busy)return
 busy=true
 try{await fn()}catch(err){failure(err)}finally{busy=false}
}
document.addEventListener('click',ev=>{
 const btn=ev.target.closest('[data-act]')
 if(!btn)return
 const task=btn.dataset.act
 if(activeVoice&&task==='close'){sheet.close();return}
 guarded(()=>act(task,JSON.parse(btn.dataset.value||'null')))
})
sheet.addEventListener('close',()=>{
 activeVoice?.stop()
 if(!sheet.open){submitAction=null;contents.replaceChildren()}
})
document.addEventListener('submit',ev=>{
 ev.preventDefault()
 const form=ev.target
 const handle=form.dataset.form==='pair'?pair:submitAction
 guarded(()=>handle(new FormData(form)))
})
window.addEventListener('beforeinstallprompt',ev=>{ev.preventDefault();install=ev})
window.starsFocus=async id=>{
 tab='Feed';filter=''
 if(sheet.open)sheet.close()
 render()
 await refresh()
 if(typeof id==='string'){
   const match=rows('feed').find(({v})=>v.id===id)
   if(match?.state.sessions.some(v=>v.id===match.v.session)){
     await act('session',{host:match.host,id:match.v.session})
   }else{
     const card=[...main.querySelectorAll('article')].find(node=>node.dataset.event===id)
     card?.scrollIntoView({block:'center'})
   }
 }
}
async function start(){
 let saved
 if(!native)try{saved=localStorage.getItem('stars.language')}catch{}
 applyLanguage(saved)
 if(native){
   const stored=await bridge('hosts','')
   applyLanguage(stored.language)
   notifications=stored.enabled
   for(const h of stored.origins)hosts.set(h,Symbol())
 }else{
   if(!window.isSecureContext)throw Error(t('请通过 HTTPS 或本机回环地址打开 Stars'))
   if('serviceWorker' in navigator){
     navigator.serviceWorker.register('./sw.js').then(()=>navigator.serviceWorker.ready).then(r=>registration=r).catch(()=>{})
     navigator.serviceWorker.addEventListener('message',event=>{if(event.data?.show==='feed')window.starsFocus(event.data.id)})
   }
   notifications=localStorage.getItem('alerts')==='true'
   if(await vault('get'))hosts.set(location.origin,Symbol())
 }
 if(hosts.size)await refresh();else connect()
 if(!native&&/^#event-[a-zA-Z0-9_-]{1,128}$/.test(location.hash)){
   const id=location.hash.slice(7)
   history.replaceState(null,'',location.pathname)
   if(hosts.size)await window.starsFocus(id)
 }
 setInterval(()=>{if((!document.hidden||(!native&&notifications))&&hosts.size)refresh()},8000)
 document.addEventListener('visibilitychange',()=>{if((!document.hidden||(!native&&notifications))&&hosts.size)refresh()})
}
start().catch(failure)
})()
