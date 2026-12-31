// Private key stays on the host. The worker receives only a generic notification
// and a browser subscription via stdin. It never receives a device bearer token.
import * as webpush from 'web-push'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
const dir=path.join(os.homedir(),'.stars-bridge')
const file=path.join(dir,'vapid.json')
const run=async()=>{
  if(process.argv[2]==='--init'){
    const subject=process.argv[3]||''
    if(!/^mailto:[^@\s]+@[^@\s]+\.[^\s]+$/.test(subject))throw Error('Specify a contact mailto URI')
    fs.mkdirSync(dir,{mode:0o700,recursive:true})
    const keys=webpush.generateVAPIDKeys()
    fs.writeFileSync(file,JSON.stringify({subject,...keys}),{mode:0o600,flag:'wx'})
    fs.writeFileSync(file+'.pub',keys.publicKey,{mode:0o600,flag:'wx'})
    console.log('VAPID ready')
    return
  }
  if(process.argv[2]!=='--deliver')throw Error('invalid mode')
  const {subscription,notification}=JSON.parse(fs.readFileSync(0,'utf8'))
  const endpoint=new URL(subscription.endpoint)
  if(endpoint.protocol!=='https:'||endpoint.port||endpoint.username||endpoint.password||
     !['fcm.googleapis.com','push.services.mozilla.com','updates.push.services.mozilla.com','web.push.apple.com'].includes(endpoint.hostname))throw Error('untrusted service')
  const vapidDetails=JSON.parse(fs.readFileSync(file,'utf8'))
  try {
    await webpush.sendNotification(subscription,JSON.stringify(notification),
      {vapidDetails,TTL:180,urgency:'high',timeout:8000})
  }catch(err){
    if([404,410].includes(err.statusCode)){process.exitCode=10;return}
    throw err
  }
}
run().catch(()=>{console.error('Web Push failed. Check the local VAPID configuration and subscription.');process.exitCode=1})
