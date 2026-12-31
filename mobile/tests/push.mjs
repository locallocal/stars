// Stub the browser's push event, notifications and window APIs. No provider
// connection, test service or real subscription endpoint is required.
import {readFile} from 'node:fs/promises'
import {runInNewContext} from 'node:vm'
import assert from 'node:assert/strict'
const handlers={},shown=[],opened=[],messages=[]
let active=false
const self={
 location:'https://test.invalid/sw.js',
 addEventListener(name,callback){handlers[name]=callback},
 registration:{async showNotification(title,options){shown.push({title,...options})}},
 clients:{
  async matchAll(){return active?[{async focus(){},postMessage(m){messages.push(m)}}]:[]},
  async openWindow(url){opened.push(url)}
 }
}
runInNewContext(await readFile(new URL('../web/sw.js',import.meta.url),'utf8'),{self,URL})
async function dispatch(handler,values){
 let work
 handler({...values,waitUntil(promise){work=promise}})
 assert(work)
 await work
}
async function push(data){
 await dispatch(handlers.push,{data:{json:()=>JSON.parse(data)}})
 await dispatch(self.onnotificationclick,{notification:{...shown.at(-1),close(){}}})
}
await push('{"id":"evt_1","title":"Stars","body":"任务完成"}')
assert.equal(shown[0].body,'任务完成')
assert.equal(shown[0].tag,'stars-evt_1')
assert.deepEqual(opened,['./#event-evt_1'])
await push('{"id":"https://other.invalid","body":"","url":"https://other.invalid"}')
assert.equal(opened[1],'./')
assert.equal(shown[1].body,'点按查看工作台更新')
active=true
await push('{"id":"evt_2","body":"等待审批"}')
assert.equal(messages.at(-1).id,'evt_2')
assert.equal(messages.at(-1).show,'feed')
await push('invalid')
assert.equal(messages.at(-1).id,'')
assert.equal(shown.length,4)
console.log('PASS • push alerts, safe same-origin links, existing client focus, invalid payload fallback')
