# 任务助手与自动化

**任务助手（Bot）**可以反复执行一类工作，例如审查代码或总结每日提交。每个助手都有独立的角色设定、长期记忆、Skill 和 MCP 配置，绑定一个项目、一个执行任务的 **Agent**（如 Codex 或 Claude Code）和一个账号。切换当前项目或账号不会改变已有助手的绑定。你可以手动分配任务，也可以通过「自动化」让助手按时间或事件执行。

1. 打开项目或工作树，在「任务助手 → 我的助手」选择助手模板，或点击「新建助手」后选择「自定义助手」。
2. 填写名称，核对项目、账号和已在本机登录的 Agent。使用模板时可预览角色和建议任务。点击「创建助手」只保存配置，**不会分配任务或启用自动化**。
3. 在卡片上点击「分配任务」，按需修改建议任务后确认。到「待办请求」查看提问和审批，到「执行记录」核对结果。需要多个助手一起工作时，使用「助手群组」。

## 助手模板

| 模板 | 任务示例 | 建议触发规则 |
| --- | --- | --- |
| 代码审查 | 审查 PR 差异，按严重程度列出回归风险 | GitHub PR 开启 |
| 每日总结 | 按模块汇总当前分支昨天的提交 | 每天 09:00 |
| CI 分析 | 找出首个失败步骤，列出可能原因和复现方法 | CI 失败 |
| 测试规划 | 为变更补充边界、异常和回归测试方案 | GitHub PR 开启 |
| 架构巡检 | 检查过去七天新增的依赖和模块边界 | 周一 09:00 |
| 发布检查 | 核对候选版本、测试证据和发布阻塞项 | 本地 Webhook |

模板中的只读要求属于角色提示词，无法限制系统权限。分配任务时 Stars 才启动终端，Agent 使用所选账号的本地权限并可能消耗模型额度。建议先手动执行一次，核对结果后再设置自动化。

## 角色设定与长期记忆

桌面端和独立终端共用正在运行的 Stars 实例。将 `stars` 放入 PATH 后，可在项目目录执行以下命令。Stars 内的 Agent 会话使用专属的进度和结果汇报命令，自动化管理请从工作台或独立终端发起。

```sh
stars bot create --name Scout --agent codex --root .
stars bot list
stars bot run --bot Scout --prompt '只读检查本周测试失败记录，列出可复现的线索'
stars bot history
```

- 省略 `--root` 时使用当前目录。`--profile` 接受账号数字 ID，默认使用当前账号。助手名称为 1–24 个汉字、字母、数字、短横线或下划线，保留 `everyone`。`--bot` 可传名称或数字 ID。助手无法使用 Shell 代替 Agent。
- `stars bot list` 返回的 `home` 指向独立目录。在助手卡片上点「角色设定」可编辑 `SOUL.md`，描述角色、规范和边界。点「长期记忆」可编辑 `MEMORY.md`，保存项目经验和偏好。按 Shift + Enter 换行，Enter 提交。外部编辑器和具备相应文件权限的 Agent 也可编辑。每次分配任务都会读取两个文件的最新内容并随任务发给 Agent。
- 文件限 UTF-8，每份最多 32 KiB。编辑期间若磁盘内容已更改，Stars 拒绝覆盖，可复制草稿后重新打开合并。请勿将凭据写入角色与记忆文件、筛选词、任务或回复。任务及回复各限 16 KiB。敏感内容检测无法覆盖所有格式。
- 一个助手同时只能处理一项任务，等待答复或审批期间也无法接收新任务。`stars bot pause --bot Scout` 阻止分配新任务，正在执行的会话继续运行。`resume` 恢复。完成任务并解散相关助手群组后可用 `archive` 归档，移除自动化规则并保留原名称、角色与记忆文件和历史记录。

## 为单个助手添加 Skill 与 MCP

在「任务助手 → 我的助手」找到目标助手，点击卡片上的「Skill 与 MCP」。面板列出技能和 MCP 服务的名称。点击各栏的文件夹图标可打开对应目录，点击「刷新」可重新读取名单。**同一助手的各次会话共享这些配置**。即使两个助手绑定同一项目、Agent 和账号，它们也各自管理自己的技能和服务。普通项目会话不会继承这些安装。

选择「在会话中添加」，输入需求并确认分配任务。已有任务在运行时，选择「打开会话」直接告诉助手。下面两种请求分别演示如何保存工作步骤和接入工具。

- **Skill**　“把发布前检查保存为你的 `release-check` 技能。每次先检查版本号、测试结果和变更日志。列出阻塞项，等我确认后再发布。”
- **MCP**　“只给你添加名为 `builds` 的 MCP 服务，用本机已有的 `build-mcp --read-only` 启动。先列出可用工具，暂时不要触发构建。”

安装后刷新面板，核对名称。Stars 在下次分配任务时重新读取技能索引，助手按需查看相关的 `SKILL.md`。支持原生发现的 Agent 会在新会话中读取对应配置，具体支持取决于 Agent 和版本。刷新面板不会重启 Agent。当前会话可直接读取技能文件，也可通过下面的 Stars 命令调用 MCP 工具。

### 在助手会话中使用命令

以下命令供 Agent 在目标助手正在运行的会话内执行。Stars 校验会话归属，无需传入助手名称或编号。独立终端和普通项目会话无法用这些命令给助手安装工具。

| 操作 | 命令 |
| --- | --- |
| 查看已安装技能 | `"$STARS_CLI" bot skill list` |
| 从标准输入安装单文件技能 | `"$STARS_CLI" bot skill install release-check < ./SKILL.md` |
| 查看已配置的 MCP 服务 | `"$STARS_CLI" bot mcp list` |
| 添加本地服务 | `"$STARS_CLI" bot mcp add builds -- build-mcp --read-only` |
| 添加远程服务 | `"$STARS_CLI" bot mcp add docs --url https://docs.example.com/mcp` |
| 查看某个服务的工具和参数 | `"$STARS_CLI" bot mcp tools builds` |
| 从标准输入传入 JSON 对象并调用工具 | `"$STARS_CLI" bot mcp call builds latest_build < ./arguments.json` |
| 移除服务配置 | `"$STARS_CLI" bot mcp remove builds` |

示例中的程序、地址、工具名和参数请替换为已核验的实际值。添加同名技能或服务会失败，原内容保留。单文件技能要求非空 UTF-8 文本，最大 64 KiB。多文件技能可放在 `<助手主目录>/skills/<技能名>/SKILL.md`，配套脚本和资料放在同一技能目录内。技能名限 1–64 个字母、汉字、数字、短横线或下划线。

MCP 配置保存在助手主目录内。Codex 使用 `.codex/config.toml`，Kimi 使用 `.kimi/mcp.json`，Cursor 使用 `.cursor/mcp.json`，Qwen 使用 `.qwen/settings.json`，OpenCode 使用 `.config/opencode/opencode.json`，其余助手使用 `mcp/servers.json`。请用助手会话里的 Stars 命令安装，以免第三方安装脚本自行修改项目或系统配置。

Stars 通用 MCP 客户端支持本地 stdio 和 Streamable HTTP（JSON 或 SSE 响应）。远程地址使用 HTTPS，本机回环地址也可用 HTTP。客户端提供工具列表和调用，暂不处理 OAuth 登录或旧版独立 SSE 端点。每次调用超时 30 秒，请求最多 128 KiB，单次响应最多 1 MiB。

**先核对来源和权限。** 每个助手使用独立的 `HOME`。在 macOS 和 Linux 上，Stars 可通过符号链接复用绑定账号已有的独立登录文件，其他登录方式首次运行时可能需要重新登录 Agent。目录分开管理无法限制同一系统用户下程序的文件访问权限。列出本地 MCP 工具也会启动配置的程序，远程调用会将参数发给服务方。请勿把密钥写入聊天、技能文件或命令行。

## 待办请求与执行记录

在 Stars 管理的执行会话内，Agent 通过会话专属通道报告问题和结果。

```sh
stars worker question '本次需要核对哪个版本？'
# 收到答复并完成工作后再报告结论
stars worker done '已核对版本，全部单元测试通过，集成测试待跑'
```

`question` 将任务列入「待办请求」。命令发送后即返回，Agent 需要等待明确回复。可在工作台回复，或从独立终端用 `stars bot needs` 查看任务，再用 `stars bot reply --id 8 --text 'v0.6'` 回答。这里的 ID 是任务编号。回复只发到仍待答的原会话。涉及权限和原生审批时，回到对应终端处理，普通文本回复不授予权限。

原生审批和提问同时存在时，先处理审批。Stars 识别到审批结束后，「待办请求」会重新显示原问题。`stars worker heartbeat '已完成只读检查'` 可汇报进展，不会清除待办。`done` 表示 Agent 主动报告了执行结果，仍需自行核对。进程正常退出却未上报结论时，Stars 标明未提交结论。重新启动后，上个实例未完成的任务标为中断，不会重发。「执行记录」显示全部活动任务和最近 80 项。

## 分配群组任务

每个助手群组支持 2–16 个不同的助手。在「创建助手群组」中选择成员，点击「创建群组」并输入名称。分配群组任务时，在消息开头写 `@everyone` 或一个或多个 `@成员`，用空格隔开。下列示例使用第 1 个群组，实际 ID 以 `list` 返回值为准。

```sh
stars bot create --name Atlas --agent claude
stars bot crew create --name Ship --members Scout,Atlas
stars bot crew list
stars bot crew send --id 1 --prompt '@everyone 按各自职责只读检查发布准备情况，回报阻塞项'
stars bot crew history
```

在工作台分配群组任务前，请核对确认框中的成员、账号和路径。填错成员名时可直接在原文上修改。Stars 会统一检查成员、目录、文件和正在执行的任务。通过检查后各成员在自己的工作目录和会话执行。若需并行修改代码，请为成员分配不同的工作树。「群组执行结果」按批次汇总已提交的结果数量、各成员结论与未完成状态，不额外调用模型。`stars bot crew disband --id 1` 解散该组，保留成员和任务记录。

## 自动化

在助手卡片上点击「添加自动化」，模板会预选建议规则。也可以在「自动化」中选择助手。核对或更换触发规则，点击「填写指令」编辑任务。每条规则只用一种触发方式。**确认创建后会立即启用自动化，触发时直接分配任务**。以下命令是独立示例，请按需选择。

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

事件依赖已配置的集成或主动触发。可选 `--match` 对清理后的摘要做区分大小写的子串匹配，留空匹配该类型的所有事件。可用 `stars trigger github.ci 'org/repo check failed'` 向运行中的实例提交本地事件，**这会真实触发所有匹配且已启用的自动化规则**。入队回执仅代表接收事件，请在「自动化」和「执行记录」中查看结果。

Stars 将外部摘要限长、清理控制字符、尝试脱敏并作为不可信 JSON 数据附加到任务。每条规则保留最近摘要的哈希，60 秒内连续相同投递会跳过。摘要仍会进入 Agent 上下文，请谨慎选用事件来源、筛选词及账号权限。

- `stars schedule pause --id 1` 暂停，`resume` 恢复，`remove` 移除。`run` 独立执行一次，不改变下一次触发时间。此处 ID 是自动化规则编号。
- 同一数据目录只有一个调度实例，桌面端关闭时不执行。重启跳过已错过的时间点，唤醒时延迟至少一分钟的自动化任务也会跳过。若助手正在忙，Stars 会记录原因并跳过本次执行。未能分配的任务不会自动重试。
- 本地 SQLite 保存配置、自动化任务原文、运行摘要与状态。角色、记忆、技能和 MCP 配置文件位于 Stars 数据目录下的 `bots/bot-<编号>/`。这些都是本地明文数据，请妥善管理目录权限和备份。

## 离线验证

`cargo test --locked --offline bots::` 使用临时目录、内存数据库、模拟会话事件和 GPUI 测试窗口，覆盖调度、重启、凭据过滤、并发编辑、技能与 MCP 配置隔离、群组任务分配、待办回复和多尺寸视图。MCP 测试使用本地模拟进程和回环 HTTP 服务，需要允许监听本机端口。测试不连接外部服务，不启动真实 Agent。
