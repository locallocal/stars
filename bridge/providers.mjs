// Long-lived, outbound-only transports. No public chat callback listener.
import {App} from '@slack/bolt'
import * as lark from '@larksuiteoapi/node-sdk'
import {WSClient} from '@wecom/aibot-node-sdk'
const required = k => {
  if(!process.env[k]) throw Error('缺少 '+k)
  return process.env[k]
}
const failed = () => console.error('消息传输失败，请检查授权和通道状态。')
const deliver = (fn,msg) => void fn(msg).catch(failed)
const stamp = t => t > 1e12 ? Number(t) : Number(t)*1000

export function provider(kind, channel) {
  if(kind==='slack'){
    const app = new App({token:required('STARS_SLACK_BOT_TOKEN'),appToken:required('STARS_SLACK_APP_TOKEN'),socketMode:true})
    return {
      start: async receive=>{
        function message(event){
          if(event.bot_id || event.subtype || !event.text) return
          deliver(receive,{id:event.ts,user:event.user,channel:event.channel,thread:event.thread_ts||event.ts,
            time:stamp(event.ts),text:event.text.replace(/^<@[^>]+>\s*/,'')})
        }
        app.event('app_mention',async ({event})=>message(event))
        app.event('message',async ({event})=>{if(event.channel_type==='im') message(event)})
        app.action(/^stars_(approve|reject)$/,async ({body,action,ack})=>{
          await ack()
          const payload=body.message
          deliver(receive,{id:action.action_ts,user:body.user.id,channel:body.channel?.id,
            thread:payload?.thread_ts||payload?.ts,time:stamp(action.action_ts),
            text:action.action_id.slice(6)+' '+action.value})
        })
        app.error(async()=>failed())
        await app.start()
      },
      send:async(text,card,thread)=>{
        const blocks=[{type:'section',text:{type:'plain_text',text:text.slice(0,2900)}}]
        if(card && ['gate','approval'].includes(card.kind)){
          blocks.push({type:'actions',elements:['approve','reject'].map((v,i)=>({
            type:'button',style:i?'danger':'primary',text:{type:'plain_text',text:i?'驳回':'批准'},
            action_id:'stars_'+v,value:card.id
          }))})
        }
        await app.client.chat.postMessage({channel,text,blocks,thread_ts:thread,mrkdwn:false,unfurl_links:false,unfurl_media:false})
      }
    }
  }
  if(kind==='feishu'){
    const config={appId:required('STARS_FEISHU_APP_ID'),appSecret:required('STARS_FEISHU_APP_SECRET'),loggerLevel:lark.LoggerLevel.error}
    const client=new lark.Client(config)
    const socket=new lark.WSClient(config)
    return {
      start:receive=>socket.start({eventDispatcher:new lark.EventDispatcher({}).register({
        'im.message.receive_v1':async({sender,message})=>{
          if(sender.sender_type!=='user'||message.message_type!=='text')return
          const text=JSON.parse(message.content).text.replace(/^@_user_\d+\s*/,'')
          deliver(receive,{id:message.message_id,channel:message.chat_id,user:sender.sender_id.open_id,
            time:stamp(message.create_time),thread:message.root_id||message.message_id,text})
        }
      })}),
      send:async(text,card,thread)=>{
        const data=card?{msg_type:'interactive',content:JSON.stringify({
          header:{template:'blue',title:{tag:'plain_text',content:'Stars · '+card.id.slice(0,10)}},
          elements:[{tag:'div',text:{tag:'plain_text',content:text}}]
        })}:{msg_type:'text',content:JSON.stringify({text})}
        const res=thread ? await client.im.message.reply({path:{message_id:thread},data})
          : await client.im.message.create({params:{receive_id_type:'chat_id'},data:{...data,receive_id:channel}})
        if(res.code!==0)throw Error('飞书消息失败')
      }
    }
  }
  if(kind==='wecom'){
    const socket=new WSClient({botId:required('STARS_WECOM_BOT_ID'),secret:required('STARS_WECOM_SECRET')})
    return {
      start:receive=>new Promise((ready,reject)=>{
        socket.on('error',failed)
        socket.on('message.text',({body:b})=>{
          const user=b.from?.userid
          deliver(receive,{id:b.msgid,user,channel:b.chatid||user,text:b.text?.content??'',
            time:b.create_time ? stamp(b.create_time) : Date.now()})
        })
        const timeout=setTimeout(()=>reject(Error('企业微信连接超时')),30000)
        socket.once('authenticated',()=>{clearTimeout(timeout);ready()})
        socket.connect()
      }),
      send:async text=>{
        const content=text.replace(/[\[\]()*_!#~|\\\x60]/g,' ').slice(0,1000)
        await socket.sendMessage(channel,{msgtype:'markdown',markdown:{content:'**Stars**\n'+content}})
      }
    }
  }
  throw Error('选择 slack、feishu 或 wecom')
}
