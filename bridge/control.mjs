// Only explicit allowlisted chat members can invoke a small set of typed actions.
// A card's short reference is resolved against the current authenticated feed.
const help = 'Stars · bots（任务助手） / feed（动态） / @助手名称 任务 / approve 编号 / reject 编号 原因 / reply 编号 内容'
const kinds = {approval:'待审批', native:'请在原生终端确认', question:'待答复', waiting:'等待输入', bot:'任务助手', done:'已完成'}
export const safe = v => String(v ?? '').replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/gu, ' ')
  .replaceAll('@','＠').replaceAll('<','＜').replaceAll('>','＞').replace(/https?:\/\//gi,'').slice(0,500)
export const cardText = c => [
  'Stars · '+(kinds[c.kind] || '动态')+'  #'+c.id.slice(0,10),
  safe(c.title), safe(c.text), '+'+(c.added??0)+'  −'+(c.deleted??0),
  ...(c.kind==='approval' ? ['approve '+c.id.slice(0,10)+'  ·  reject '+c.id.slice(0,10)+' 原因'] :
      ['waiting','question'].includes(c.kind) ? ['reply '+c.id.slice(0,10)+' 内容'] : [])
].join('\n')

export function action(input, state) {
  const line = input.trim()
  if (!line || line.length > 6000) return {response:help}
  if (/^(feed|状态)$/i.test(line)) return {response:state.feed.slice(0,4).map(cardText).join('\n\n') || '暂无动态'}
  if (/^(bots|任务助手|星使)$/i.test(line)) return {response:state.bots.filter(b=>b.enabled).map(b=>'@'+safe(b.name)).join(' · ') || '暂无可用的任务助手'}
  const task = /^@(\S+)\s+([\s\S]+)$/.exec(line)
  if (task) {
    const bot = state.bots.find(b=>b.name.toLowerCase()===task[1].toLowerCase() && b.enabled)
    if(!bot)return {response:'任务助手不存在或已暂停'}
    const projects=state.projects.filter(p=>bot.project==null || p.id===bot.project)
    if(!projects.length)return {response:'请先在桌面端添加项目'}
    const selected=/^--project\s+(\d+)\s+([\s\S]+)$/.exec(task[2])
    const project=selected?projects.find(p=>p.id===Number(selected[1])):projects.length===1?projects[0]:null
    if(!project || (!selected && /^--project\b/.test(task[2]))) {
      const choices=projects.map(p=>p.id+' '+safe(p.name)).join(' · ')
      return {response:'请指定项目，用法为 @'+safe(bot.name)+' --project 编号 任务\n'+choices}
    }
    return {action:'bot',bot:bot.id,project:project.id,text:selected?.[2]??task[2]}
  }
  const m = /^(approve|reject|reply|批准|驳回|回复)\s+#?([a-f0-9]{10,24})(?:\s+([\s\S]+))?$/i.exec(line)
  if (!m) return {response:help}
  const matches = state.feed.filter(c=>c.id.startsWith(m[2].toLowerCase()))
  if (matches.length!==1) return {response:'请求已变更，请重新查看 feed'}
  const c=matches[0], text=m[3]?.trim()||'', event=c.id
  const verb = ({'批准':'approve','驳回':'reject','回复':'reply'})[m[1]]||m[1].toLowerCase()
  if (verb==='reply' && !text) return {response:'请附上答复内容'}
  if (c.kind==='approval' && verb!=='reply') return {action:'approval',job:c.job,event,decision:verb,text}
  if (verb==='reply' && c.kind==='question') return {action:'answer',job:c.job,event,text}
  if (verb==='reply' && c.kind==='waiting') return {action:'reply',session:c.session,event,text}
  return {response:'操作与卡片不匹配，原生确认请在终端核对'}
}

export function controller({channel, users, api, send, remember=()=>{}, previous={}}) {
  if (!channel || !users?.length || users.some(v=>!v||v==='*')) throw Error('请指定消息通道与成员白名单')
  const received=new Set(previous.received), delivered=new Set(previous.delivered), threads=new Map(previous.threads)
  const persist=()=>remember({received:[...received].slice(-1024),delivered:[...delivered].slice(-512),threads:[...threads].slice(-128)})
  const mark=(set,id,n)=>{set.add(id); if(set.size>n)set.delete(set.values().next().value);persist()}
  const onMessage=async m=>{
    if (m.channel!==channel || !users.includes(m.user) || !m.id || received.has(m.id) ||
      !Number.isFinite(m.time) || Math.abs(Date.now()-m.time)>300000) return
    mark(received,m.id,1024)
    const reply=text=>send(text,null,m.thread)
    let result
    try {
      const cmd=action(m.text,await api())
      if (cmd.response) return await reply(cmd.response)
      result=await api(cmd)
      const job=cmd.action==='bot' && /#(\d+)/.exec(result.message||'')
      if (job && m.thread) {
        threads.set(Number(job[1]),m.thread)
        if(threads.size>128)threads.delete(threads.keys().next().value)
        persist()
      }
    } catch {return reply('操作未确认，请查看 feed 或检查工作台，不要重复提交。')}
    return reply(safe(result.message??'已提交'))
  }
  // Only initial pending decisions are sent on the first connection. Avoid
  // forwarding old history into a newly configured team channel.
  let first=!previous.delivered
  const poll=async()=>{
    const {feed}=await api()
    for(const c of feed.slice().reverse()){
      if(delivered.has(c.id))continue
      if(!first || !['bot','done'].includes(c.kind))await send(cardText(c),c,threads.get(c.job))
      mark(delivered,c.id,512)
    }
    first=false
  }
  return {onMessage,poll}
}
