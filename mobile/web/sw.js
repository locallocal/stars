// Cache only known static resources. Never intercept API traffic or credentials.
const cacheName = 'stars-companion-v4'
const shell = [
 './','./app.js','./style.css','./icon.svg','./icon-192.png','./icon-512.png','./manifest.webmanifest',
 './agents/agy.png','./agents/codex.png','./agents/claude.svg','./agents/kimi.png','./agents/grok.svg',
 './agents/mcode.png','./agents/zcode.png','./agents/qoder.png','./agents/traecli.svg','./agents/pi.svg'
]
const known = new Set(shell.map(path => new URL(path, self.location).href))
self.oninstall = e => e.waitUntil(caches.open(cacheName).then(cache=>cache.addAll(shell)).then(()=>self.skipWaiting()))
self.onactivate = e => e.waitUntil((async()=>{
  for(const key of await caches.keys()) if(key.startsWith('stars-companion-') && key!==cacheName) await caches.delete(key)
  await self.clients.claim()
})())
self.onfetch = e => {
  if (e.request.method !== 'GET' || !known.has(e.request.url) || e.request.headers.has('Authorization')) return
  e.respondWith((async()=>{
    const cache=await caches.open(cacheName)
    try {
      const response=await fetch(e.request,{cache:'no-cache',redirect:'error'})
      if(response.ok) await cache.put(e.request,response.clone())
      return response
    } catch(error){return await cache.match(e.request) || Response.error()}
  })())
}
const cleanId=value=>typeof value==='string'&&/^[a-zA-Z0-9_-]{1,128}$/.test(value)?value:''
self.addEventListener('push',event=>{
 let payload={}
 try{payload=event.data?.json()||{}}catch{}
 const id=cleanId(payload.id)
 const body=typeof payload.body==='string'&&payload.body.trim()?payload.body.slice(0,120):'点按查看工作台更新'
 event.waitUntil(self.registration.showNotification('Stars',{
   body,tag:'stars-'+id,icon:'./icon-192.png',data:{id}
 }))
})
self.onnotificationclick = e => {
  e.notification.close()
  const id=cleanId(e.notification.data?.id)
  e.waitUntil((async()=>{
    const windows=await self.clients.matchAll({type:'window',includeUncontrolled:true})
    if(windows.length){await windows[0].focus(); windows[0].postMessage({show:'feed',id});return}
    await self.clients.openWindow(id?'./#event-'+id:'./')
  })())
}

// Browsers can decline this registration or run it less often than requested.
// Read only event identifiers. Do not cache API responses or post mutations.
self.addEventListener('periodicsync',event=>{
 if(event.tag==='stars-feed')event.waitUntil(checkUpdates())
})
async function checkUpdates(){
 const db=await new Promise((resolve,reject)=>{
  const req=indexedDB.open('stars.v1',1)
  req.onupgradeneeded=()=>req.result.createObjectStore('device')
  req.onsuccess=()=>resolve(req.result)
  req.onerror=()=>reject(req.error)
 })
 function access(key,value){
   return new Promise((resolve,reject)=>{
     const tx=db.transaction('device',value?'readwrite':'readonly'),s=tx.objectStore('device')
     const q=value?s.put(value,key):s.get(key)
     tx.oncomplete=()=>resolve(q.result);tx.onabort=()=>reject(tx.error)
   })
 }
 try{
   if(!await access('alerts'))return
   const item=await access('pair')
   if(!item)return
   const token=await crypto.subtle.decrypt({name:'AES-GCM',iv:item.iv},item.key,item.data)
   const response=await fetch('/api/state',{redirect:'error',cache:'no-store',credentials:'omit',headers:{Authorization:'Bearer '+new TextDecoder().decode(token)}})
   if(!response.ok)return
   const feed=(await response.json()).feed.filter(v=>v.kind!=='bot')
   const ids=feed.map(v=>v.kind+':'+v.id)
   const old=await access('seen')
   if(!await access('alerts')||!await access('pair'))return
   await access('seen',ids)
   const fresh=old&&feed.find((_,i)=>!old.includes(ids[i]))
   if(fresh)await self.registration.showNotification('Stars · 新动态',{tag:'stars-'+fresh.id,data:{id:fresh.id},body:'点按查看工作台更新',icon:'./icon-192.png'})
 } finally { db.close() }
}
