import test from 'node:test'
import assert from 'node:assert/strict'
import {controller,action,cardText} from './control.mjs'
import {provider} from './providers.mjs'
const card={id:'a8e772bcf1abcd0000000000',kind:'approval',job:1,title:'<@here>',text:'verify',added:5,deleted:1}
const state={feed:[card],bots:[{name:'dev',enabled:true,id:42}],projects:[{id:10,name:'Stars'}]}
test('new labels retain the bot command and its previous alias',()=>{
  for(const term of ['bots','任务助手','星使'])assert.equal(action(term,state).response,'@dev')
  assert.equal(action('任务助手',{bots:[]}).response,'暂无可用的任务助手')
  assert.equal(action('@other test',state).response,'任务助手不存在或已暂停')
  assert.match(cardText(card),/^Stars · 待审批 /)
  assert.match(cardText({...card,kind:'bot'}),/^Stars · 任务助手 /)
})
test('dispatch only to active bots, replies bound to a unique live event',()=>{
  assert.equal(action('@other hi',state).action,undefined)
  assert.deepEqual(action('@dev check',state),{action:'bot',bot:42,project:10,text:'check'})
  assert.deepEqual(action('批准 a8e772bcf1',state),{action:'approval',job:1,event:card.id,decision:'approve',text:''})
  assert.equal(action('approve dead123456',state).action,undefined)
  assert.equal(action('reject '+card.id,{feed:[card,card]}).action,undefined)
  assert.equal(action('reply '+card.id+' ok',{feed:[{...card,kind:'native'}]}).action,undefined)
  assert.equal(action('reply '+card.id+' ok',{feed:[{...card,kind:'question',job:4}]}).job,4)
  assert.equal(action('reply '+card.id+' ok',{feed:[{...card,kind:'waiting',session:4}]}).session,4)
  assert.equal(action('reject '+card.id,{feed:[{...card,kind:'approval',job:5}]}).job,5)
  assert.ok(!cardText(card).includes('<@here>'))
  assert.ok(cardText(card).includes('+5  −1'))
  assert.throws(()=>provider('none','x'))
})
test('task dispatch never guesses between projects or changes a project bot binding',()=>{
  const workspace={...state,projects:[...state.projects,{id:11,name:'UI'}]}
  assert.equal(action('@dev check',workspace).action,undefined)
  assert.deepEqual(action('@dev --project 11 check',workspace),{action:'bot',bot:42,project:11,text:'check'})
  const bound={...workspace,bots:[{...state.bots[0],project:10}]}
  assert.equal(action('@dev --project 11 check',bound).action,undefined)
  assert.equal(action('@dev check',bound).project,10)
  assert.equal(action('@dev --project 10',bound).action,undefined)
})
test('identity allowlist, timestamp, retry deduplication, thread routing and restart',async()=>{
  const sent=[],calls=[]
  let saved
  const cfg={channel:'C1',users:['U1'],api:async cmd=>{if(!cmd)return state;calls.push(cmd);return {message:'已分配任务 #17'}},
    send:async(...args)=>sent.push(args),remember:data=>{saved=data}}
  const b=controller(cfg)
  const m={channel:'C1',user:'U1',time:Date.now(),id:'evt1',thread:'origin',text:'@dev run'}
  for(const invalid of [{channel:'wrong'},{user:'forbidden'},{time:1},{id:null}])await b.onMessage({...m,...invalid})
  assert.deepEqual(calls,[])
  await b.poll()
  await b.onMessage(m)
  await b.onMessage(m)
  assert.equal(calls.length,1)
  state.feed.unshift({...card,id:'ef23c92481',kind:'done',job:17})
  await b.poll()
  assert.equal(sent.at(-1)[2],'origin')
  const restart=controller({...cfg,previous:saved})
  await restart.poll()
  await restart.onMessage(m)
  assert.equal(calls.length,1)
  assert.equal(sent.length,3)
})
