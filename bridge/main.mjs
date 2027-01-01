import {createHash} from 'node:crypto'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import {setTimeout as wait} from 'node:timers/promises'
import {controller} from './control.mjs'
import {provider} from './providers.mjs'

async function main(){
  const [kind,mode]=process.argv.slice(2)
  const channel=process.env.STARS_BRIDGE_CHANNEL
  const users=(process.env.STARS_BRIDGE_USERS||'').split(',').map(s=>s.trim()).filter(Boolean)
  if(!['slack','feishu','wecom'].includes(kind)||!channel||!users.length||users.includes('*'))throw Error('invalid channel')
  const port=Number(process.env.STARS_BRIDGE_PORT||7827)
  if(!Number.isInteger(port)||port<1||port>65535)throw Error('invalid port')
  const dir=path.join(os.homedir(),'.stars-bridge')
  fs.mkdirSync(dir,{mode:0o700,recursive:true})
  const st=fs.lstatSync(dir)
  if(!st.isDirectory() || (process.getuid && ((st.mode&0o077) || st.uid!==process.getuid())))throw Error('private directory required')
  const id=createHash('sha256').update(JSON.stringify([kind,channel,port])).digest('hex')
  const file=path.join(dir,id)
  const save=(file,object)=>{
    const tmp=file+'.'+process.pid
    fs.writeFileSync(tmp,JSON.stringify(object),{mode:0o600,flag:'wx'})
    fs.renameSync(tmp,file)
  }
  let token
  async function request(route,body){
    const headers={'Content-Type':'application/json'}
    if(token)headers.Authorization='Bearer '+token
    const res=await fetch('http://127.0.0.1:'+port+'/api/'+route,{
      headers,method:body?'POST':'GET',body:body?JSON.stringify(body):undefined,
      redirect:'error',signal:AbortSignal.timeout(15000)
    })
    if(!res.ok)throw Error('starsd rejected request')
    return res.json()
  }
  if(mode==='--pair'){
    const code=fs.readFileSync(0,'utf8').trim()
    if(!/^\d{8}$/.test(code))throw Error('invalid code')
    const result=await request('pair',{code,name:'IM · '+kind})
    save(file,{token:result.token})
    console.log('已配对。请单独启动消息平台集成服务。')
    return
  }
  if(mode)throw Error('invalid mode')
  token=process.env.STARS_BRIDGE_TOKEN||JSON.parse(fs.readFileSync(file,'utf8')).token
  const api=body=>request(body?'action':'state',body)
  await api()
  const conn=provider(kind,channel)
  const memo=file+'.events'
  const bridge=controller({channel,users,api,send:conn.send,
    previous:fs.existsSync(memo)?JSON.parse(fs.readFileSync(memo,'utf8')):{},
    remember:data=>save(memo,data)})
  await conn.start(bridge.onMessage)
  console.log('Stars · 消息平台集成 · '+kind)
  for(;;){
    try{await bridge.poll()}
    catch {console.error('同步失败，请核对配对与消息通道。')}
    await wait(6000)
  }
}
main().catch(()=>{console.error('消息平台集成未启动，请检查 docs/bridge.md 中的配置与授权。');process.exit(1)})
