# 星使 · 常驻 AI 助手与自动化

星使（Star Bot）是为固定职责配置的 AI 助手。每位星使都有独立的角色和长期记忆，并绑定项目、Agent 和账号。切换当前项目或账号不会改变已有星使的绑定。

1. 打开项目或工作树，在「星使 → 我的星使」选择常用模板，或点击「新建星使」从空白开始。
2. 填写名称，核对项目、账号和已在本机登录的 Agent。使用模板时可预览角色和建议任务。点击「创建星使」只保存配置，**不会派发任务或启用计划**。
3. 在卡片上点击「派发任务」，按需修改建议任务后确认。到「待处理」查看提问和审批，到「运行记录」核对结果。需要多位星使一起工作时使用「群组」。

## 常用模板

| 模板 | 任务示例 | 建议触发规则 |
| --- | --- | --- |
| 代码审查 | 审查 PR 差异，按严重程度列出回归风险 | GitHub PR 开启 |
| 每日总结 | 按模块汇总当前分支昨天的提交 | 每天 09:00 |
| CI 分析 | 找出首个失败步骤，列出可能原因和复现方法 | CI 失败 |
| 测试规划 | 为变更补充边界、异常和回归测试方案 | GitHub PR 开启 |
| 架构巡检 | 检查过去七天新增的依赖和模块边界 | 周一 09:00 |
| 发布检查 | 核对候选版本、测试证据和发布阻塞项 | 本地 Webhook |

模板中的只读要求属于角色提示词，无法限制系统权限。派发时 Stars 才启动终端，Agent 使用所选账号的本地权限并可能消耗模型额度。建议先手动派发一次，核对结果后再设置自动化。

## 单个星使与长期记忆

桌面端和独立终端共用正在运行的 Stars 实例。将 `stars` 放入 PATH 后，可在项目目录执行以下命令。Stars 内的 Agent 会话使用专属回报命令，自动化管理请从工作台或独立终端发起。

```sh
stars bot create --name Scout --agent codex --root .
stars bot list
stars bot run --bot Scout --prompt '只读检查本周测试失败记录，列出可复现的线索'
stars bot history
```

- 省略 `--root` 时使用当前目录。`--profile` 接受账号数字 ID，默认使用当前账号。Bot 名称为 1–24 个汉字、字母、数字、短横线或下划线，保留 `everyone`。`--bot` 可传名称或数字 ID。Shell 无法作为 Bot 执行器。
- `stars bot list` 返回的 `home` 指向独立目录。`SOUL.md` 描述角色、规范和边界，`MEMORY.md` 保存项目经验和偏好。可从星使卡片编辑，Shift + Enter 换行，Enter 提交。外部编辑器和具备相应文件权限的 Agent 也可编辑。每次派发都会读取两个文件的最新内容并随任务发给 Agent。
- 文件限 UTF-8，每份最多 32 KiB。编辑期间若磁盘内容已更改，Stars 拒绝覆盖，可复制草稿后重新打开合并。请勿将凭据写入认知文件、筛选词、任务或回复。任务及回复各限 16 KiB。敏感内容检测无法覆盖所有格式。
- 同一 Bot 同时只有一个未完成任务，等待答复或审批也会占用它。`stars bot pause --bot Scout` 阻止后续派发，正在执行的会话继续运行。`resume` 恢复。完成任务并解散相关 Crew 后可用 `archive` 归档，移除计划并保留原名称、认知文件和历史记录。

## 待处理与运行记录

在 Stars 管理的执行会话内，Agent 通过会话专属通道报告问题和结果。

```sh
stars worker question '本次需要核对哪个版本？'
# 收到答复并完成工作后再报告结论
stars worker done '已核对版本，全部单元测试通过，集成测试待跑'
```

`question` 将任务列入「待处理」。命令发送后即返回，Agent 需要等待明确回复。可在工作台回复，或从独立终端用 `stars bot needs` 查看任务，再用 `stars bot reply --id 8 --text 'v0.6'` 回答。这里的 ID 是任务编号。回复只发到仍待答的原会话。涉及权限和原生审批时，回到对应终端处理，普通文本回复不授予权限。

原生审批和提问同时存在时，先处理审批。Stars 识别到审批结束后，收件箱会恢复原问题。`stars worker heartbeat '已完成只读检查'` 可回报进展，不会清除待办。`done` 表示 Agent 主动回报结论，仍需自行核对。进程正常退出却未上报结论时，Stars 标明未提交结论。重新启动后，上个实例未完成的任务标为中断，不会重发。运行记录显示全部活动任务和最近 80 项。

## 群组联合派发

每个群组（Crew）支持 2–16 位不同的星使。选择成员后新建群组，在消息开头写 `@everyone` 或一个或多个 `@成员`，用空格隔开。下列示例使用第 1 个群组，实际 ID 以 `list` 返回值为准。

```sh
stars bot create --name Atlas --agent claude
stars bot crew create --name Ship --members Scout,Atlas
stars bot crew list
stars bot crew send --id 1 --prompt '@everyone 按各自职责只读检查发布准备情况，回报阻塞项'
stars bot crew history
```

在工作台派发前，请核对确认框中的成员、账号和路径。填错成员名时可直接在原文上修改。派发前统一检查成员、目录、文件和在途任务。通过检查后各成员在自己的工作目录和会话执行。若需并行修改代码，请为成员分配不同的 Worktree。Crew 按批次汇总回报数量、各成员结论与未完成状态，不额外调用模型。`stars bot crew disband --id 1` 解散该组，保留成员和任务记录。

## 自动化

从星使卡片点击「添加计划」，模板会预选建议规则。也可以在「自动化」中选择星使。核对或更换触发规则，点击「填写指令」编辑任务。每个计划只用一种触发方式。**确认创建计划后会立即启用，触发时直接派发任务**。以下命令是独立示例，请按需选择。

```sh
stars schedule add --bot Scout --preset daily --prompt '汇总昨日提交'
stars schedule add --bot Scout --cron '0 9 * * 1-5' --prompt '只读检查工作日早报'
stars schedule add --bot Scout --rrule 'FREQ=WEEKLY;BYDAY=FR;BYHOUR=17;BYMINUTE=0;COUNT=4' --prompt '生成本周发布摘要'
stars schedule add --bot Scout --event github.ci --match 'org/repo' --prompt '只读分析本仓库 CI 失败原因'
stars schedule list
```

| 规则 | 语义 |
| --- | --- |
| `--preset` | `hourly` 每小时整点，`daily` 每天 09:00，`weekdays` 周一至周五 09:00，`weekly` 周一 09:00 |
| `--cron` | 本地时区，依次为分、时、日、月、星期 |
| `--rrule` | 单个 RRULE，可省略 `RRULE:` 前缀。以创建后的下一整分钟为 DTSTART，保留原始锚点，最小粒度一分钟。有限规则用尽后停用 |
| `--event` | `github.pr` 开启 PR，`github.ci` CI 失败，`linear.assigned` 或 `jira.assigned` 指派，`webhook` 本地事件 |

事件依赖已配置的集成或主动触发。可选 `--match` 对清理后的摘要做区分大小写的子串匹配，留空匹配该类型的所有事件。可用 `stars trigger github.ci 'org/repo check failed'` 向运行中的实例提交本地事件，**这会真实触发所有命中的已启用计划**。入队回执仅代表接收事件，结果请查看计划和运行记录。

Stars 将外部摘要限长、清理控制字符、尝试脱敏并作为不可信 JSON 数据附加到任务。每个计划保留最近摘要的哈希，60 秒内连续相同投递会跳过。摘要仍会进入 Agent 上下文，请谨慎选用事件来源、筛选词及账号权限。

- `stars schedule pause --id 1` 暂停，`resume` 恢复，`remove` 移除。`run` 独立派发一次，不改变下一次触发时间。此处 ID 是计划编号。
- 同一数据目录只有一个调度实例，桌面端关闭时不执行。重启跳过已错过的时间点，唤醒时迟到至少一分钟的计划也会跳过。若 Bot 忙碌，计划记录原因并跳过本次执行。未完成的派发不会自动重试。
- 本地 SQLite 保存配置、计划任务原文、运行摘要与状态。认知文件位于 Stars 数据目录下的 `bots/bot-<编号>/`。这些都是本地明文数据，请妥善管理目录权限和备份。

## 离线验证

`cargo test --locked --offline bots::` 使用临时目录、内存数据库、模拟会话事件和 GPUI 测试窗口，覆盖调度、重启、凭据过滤、并发编辑、联合派发、待办回复和多尺寸视图。测试不连接外部服务，不启动真实 Agent。
