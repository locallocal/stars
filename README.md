# Stars · v1.0 GA

Stars 把本地 Shell 和多个 CLI Agent 放进同一个原生桌面窗口。可以在左栏切换会话，在中间操作终端，在右侧查看文件和 Git 变更。工作范围依据《Stars 功能设计文档》5.2 的四个阶段，布局参考《Stars UI 设计文档》第 3、4 节和 [One](https://one.stormzhang.com/)。

## 第一次打开

当前通用本地包面向 Apple Silicon 与 Intel，构建目标为 macOS 13.0 及以上。双击 `dist/Stars.app`，或在项目根目录执行以下命令。

```sh
open dist/Stars.app
```

也可以在没有其他 Stars 实例时，从命令行指定项目。

```sh
./dist/Stars.app/Contents/MacOS/Stars "$HOME/Project/Stars"
```

1. 按 **⌘O** 选择工作目录。普通文件夹可直接使用 Shell、Agent 和文件预览。Git 项目还会展示分支、Worktree 和 Diff。
2. 按 **⌘T** 开 Shell，或按 **⌘N** 选择带绿点的 CLI。按 **⌘.** 在运行中的会话间轮换，切换不会终止后台任务。
3. 要让两个 Agent 独立改动同一个仓库，可在启动页点「新建隔离工作树」，输入 `feature_a`。Stars 从当前 HEAD 新建分支 `wt/feature_a` 和同级目录 `<仓库名>-wt-feature_a`，并切到新目录。原工作区未提交的修改留在原处。仓库须已有提交，名称限 1 至 64 位英文字母、数字、短横线或下划线。
4. 按 **⌘D** 展开右侧抽屉，点击 Files 或 Diff 中的条目在中间只读预览。Diff 汇总暂存、未暂存和未跟踪的变更。按 **Esc** 回到原终端，按 **⌘R** 刷新外部修改。
5. 关闭运行中的会话前，Stars 检查关联子进程的 TCP 监听端口。选「保持后台运行并隐藏」会隐藏当前会话，关闭整个窗口时会最小化窗口。选「终止并关闭」会结束对应进程，未保存的进程状态将丢失。已脱离进程树的独立服务可能无法检测。

退出后重新打开，历史会话以休眠记录列出。有可用日志时，点击休眠记录可先回看对话。重新启动会在原目录创建新进程并开始新的用量计数。对话续接由相应 CLI 管理。单独关闭会话会移除该条索引。移除项目保留磁盘目录、Git 分支和工作树。

## v1.0 GA 新入口

| 入口 | 功能 |
| --- | --- |
| [主机](docs/hosts.md) | 按项目或 Worktree 绑定 SSH、远程 starsd、临时 Docker 容器或云启动器，在观星台查看在线会话和资源 |
| [接管](docs/remote.md) | 启用本机服务，生成一次性配对码，查看或撤销设备。无头主机可单独运行 starsd |
| [伴侣](docs/companion.md) | 用 iOS、Android 或 PWA 查看动态、答复星使、处理决策、审阅暂存 Diff 后提交。支持可选 Web Push |
| [消息桥接](docs/bridge.md) | 将企业微信、Slack 或飞书的指定会话与成员绑定到工作台，派发任务并审批 |
| [扩展](docs/extensions.md) | 16 套主题、六语言即时切换、内置社区目录与本地导入。按权限安装主题、语言包、检视面板和工具适配器 |
| ⌘K | 模糊查找主机、工作树、会话、Bot、当前项目已加载的 GitHub / Linear 工单和快捷操作。Tab 切换分类，@ 只搜索星使 |

### 在本机试用伴侣

启动桌面端，点「接管 → 开启服务 → 生成配对码」。在同一台电脑的浏览器打开 <http://127.0.0.1:7827/>，输入 8 位数字。手机连接需使用[私网 HTTPS 入口](docs/remote.md)。需要合盖后任务继续运行时，在另一台常开设备上启动 `stars daemon`，从「主机」连接该设备。接管只在显式启用后监听端口。

[构建与验收](docs/release.md)列出了本地安装包、正式签名流程、Windows 和 Linux 构建方式及尚未完成实机验证的部分。

## 工作台操作指南

| 入口 | 可以做什么 |
| --- | --- |
| 主视口的分屏按钮 | 左右或上下分屏，拖动分隔条，放大单个窗格，将运行中的终端移至副窗 |
| [星阵编排](docs/runs.md) | 让协调器拆解目标或编辑 DAG，查看 Worker 进度、待决事项、相对起始提交的 Diff 和本机预览 |
| [竞速 Race](docs/race.md) | 给 2–5 个不同 CLI 派发同一目标，在独立工作树对比 Diff 与测试，确认后 Merge、Squash 或创建 PR |
| [星使 Star Bots](docs/bots.md) | 编辑 SOUL.md 和 MEMORY.md，建立 Crew、收件箱、Cron、RRULE 和事件计划 |
| [任务 Issues](docs/integrations.md) | 读取 GitHub Issues、PR 评论、失败的 CI 日志、Linear 和 Jira 工单，基于任务创建工作树或加入草稿 |

### 分屏与独立窗口

按 **⌘⇧D** 在右侧切分，按 **⌘⌥⇧D** 在下方切分。优先显示尚未入屏的运行中会话。没有可用会话时会出现启动页，此时可新建会话。也可将运行中会话的侧栏标签或顶部图标拖至窗格四边，在高亮位置松手。点击其他窗格会把输入焦点和项目检视器切到该会话。文件、Diff、聊天记录与终端输出可并排查看。

按 **⌘⇧W** 或拖动标签到主窗之外，将当前终端拆到新窗口。在副窗里仍可使用终端、中文输入、滚动和复制粘贴。副窗点「移回主窗」、关闭副窗或在主窗重新选择该会话即可收回。底层进程由统一引擎保有，移动视图不会重启进程。**⌘W** 在多窗格时收起当前窗格。需要终止进程时请使用侧栏会话关闭按钮并核对端口提示。

### 使用 stars 命令

桌面应用和 CLI 共用一个可执行程序。先启动桌面应用，在另一个终端将其加入当前 PATH。以下命令从源码仓库根目录执行，若已将应用拖到「应用程序」，请将目录换为 `/Applications/Stars.app/Contents/MacOS`。默认 macOS 文件系统可直接以小写 `stars` 调用 `Stars`，区分大小写的文件系统请使用完整路径或在自己的 PATH 中配置小写软链。

```sh
export PATH="$PWD/dist/Stars.app/Contents/MacOS:$PATH"
stars --version
stars --help
stars status
stars run status
stars bot list
stars schedule list
```

从目标仓库执行下列命令会创建工作树、使用本机已登录的账号向 Agent 实际发送任务，或打开本机预览。预览截图返回临时 PNG 路径，随桌面实例退出清理。

```sh
stars worktree create --name docs-review --agent codex --prompt '只读检查文档和实际参数是否一致'
stars preview open http://localhost:3000 --screenshot
```

Unix 使用用户私有套接字，Windows 使用本机命名管道。一个数据目录由一个桌面实例或守护进程拥有调度器。Stars 内的 Agent 会收到 `STARS_CLI`、`STARS_SESSION_ID`、`STARS_EVENT_SOCKET` 和 `STARS_CONTROL_SOCKET`。使用 `stars worker heartbeat '45% 已完成接口检查'`、`stars worker question '需要确认的问题'`、`stars worker done '核验结果'` 回报。自动化任务要求 CLI 允许该调用。终端写入成功不能证明模型已接受任务，首次登录、仓库信任和 CLI 自身的权限确认仍需人工处理。人工在首条自动输入前接管终端会取消本次自动输入。

### stars.yaml 项目配方

可在原仓库根目录创建下面的 `stars.yaml`。所有字段均可省略。示例会共享文件与依赖目录，请按仓库实际情况删减，特别注意共享凭证和依赖带来的权限与并发风险。

```yaml
symlinks:
  - .env
  - node_modules
port: true
setup:
  - [npm, run, prepare]
```

在独立终端执行 `stars recipe show`，核对原文件、脚本和输出指纹。使用 `stars recipe trust <完整指纹>` 授权，使用 `stars recipe revoke` 撤销。首次使用或配方内容改变时，Stars 只创建普通工作树，跳过未授权的初始化步骤。授权绑定原项目真实路径和文件内容，预热脚本引用的项目代码仍需自行审阅。

- 共享项仅允许仓库顶层普通文件或目录，禁止嵌套路径、现有软链和 .git。目标已存在时保留原文件并报告错误。
- `port` 为本次运行中的新工作树选择不同的本机端口，通过 `PORT` 传入预热命令和会话。端口不持续占用，启动开发服务器时仍需处理其他程序抢占。
- `setup` 是按顺序执行的程序与参数数组，不隐式展开 Shell 语法。单条超时 120 秒。失败时保留已创建的工作树，并提示检查目录。Race、Run、任务和普通 Git 工作树共用同一套配方。

### 运行与权限

调度在桌面端或守护进程运行时生效。退出后未完成的编排需检查状态再恢复。门禁在派发前生效，既有进程仍按本机账号权限执行。工作树、账号隔离和 CLI 来源标记无法约束同一系统用户下的恶意程序。请只为可信仓库和已核验的任务启用自动化。移动端审批见[接管说明](docs/remote.md)。


## 日常开发与审阅

### Terminal、Chat 和 Prompts

- 选中运行中的 Agent，按 **⌘⇧J** 切换 Terminal 和 Chat。宽度足够时，点分栏图标并排查看。两个视图连接同一个 PTY，输入焦点跟随点击位置。Shell 保留在终端内操作。
- Chat 显示消息、可展开的工具记录、Diff 和待审批提示。需要审批时在原生终端核对当前请求，避免把确认输入发给过时的提示。缺少结构化日志时，Chat 显示实时终端画面。
- **Enter** 发送，**Shift+Enter** 换行。输入 `@` 搜索项目文件，`@#` 搜索声明，按 Tab 选取第一条。符号检索优先处理变更文件，有扫描上限。可拖入本地文件或点加号引用图片、PDF 与代码文件。实际发送的是路径引用，是否读取附件由 CLI 决定。中文输入和系统听写走 macOS 文本输入接口。
- 右侧 **Prompts** 按时间倒序列出当前可读的指令，点「填回」或复制后可修改。草稿按会话保存在内存中。终端写入失败时保留草稿，写入成功仅表示 PTY 接收了输入。

### 交接、分叉和跨 Agent 审查

1. 在来源会话中按 **⌘⇧H** 交接，或按 **⌘⇧R** 审查。选择另一款已安装 CLI，或启动同一款 CLI 的独立进程。新会话使用当前选择的账号，原进程保留。若没有可解析的回复，交接前可以在终端选中结论。
2. 新会话的草稿包含工作区、变更文件和任务。交接包还会带上可用的最新答复、待验证事项、未决批注。检查并编辑后发送。独立审查模板会要求只读审查，实际文件权限由目标 CLI 与操作系统决定。
3. 审查子会话点击「回传」，将最新助手回复或终端选区加入父会话草稿。左栏用缩进和会话编号标明交接、审查和分叉关系。
4. 「分叉」可从当前材料建立新分支会话，或填入支持该命令的 CLI 的 `/fork`。关联会话默认共用工作树，需要隔离文件时请先建 Worktree。

### Diff 批注

在 **Diff** 中选文件，切换 Unified / Split，点击增删行写批注。右侧列表支持定位、修改、选择、解决和重开。选中同一工作树下正在运行的 Agent，勾选批注后点「发送给 Agent 修复」，检查 Chat 草稿再发送。只有成功写入 PTY 的批注会进入跟踪。刷新时按原增删行内容是否仍在变更中判定自动解决，结果需由审阅人复核。

### 账号和观星台

- 「默认」继承系统环境。在启动页或左栏账号图标可新建隔离账号。每个账号和 Agent 都有单独的 HOME、XDG、临时目录和 CLI 配置，不复制原有密钥。切换只影响后续启动。首次使用请在官方 CLI 内登录。这样做隔离配置文件与继承环境，不能替代系统用户权限隔离。使用系统钥匙串的 CLI 仍可能共用系统凭据。
- 顶栏和配额卡优先展示日志公开的 5 小时与 7 天用量。缺失时可在账号页填两个正整数作为每个 Agent 的本地 Token 预算，用空格分隔。0 关闭对应预算。带星号的用量为按分钟统计的本地滚动值，倒计时表示最早一批用量释放的时间。未提供的费用和配额显示为横线。
- **⌘⇧O** 或左侧「观星台」打开 Observatory。按 1–6 切换概览、今天、昨天、7 天、30 天、1 年，T / C / S 切换 Token、费用和会话，R 刷新，Esc 返回。支持 Agent、项目、账号、模型筛选，点击热力图或柱图查看单日模型明细。当前配额独立于历史日期。年度票根可复制。
- 统计从 Beta 建立用量记录时开始。旧会话没有可靠时间戳，保留旧指标，不把历史用量记到升级当天。成功率以记录到的进程退出状态为依据。响应时间优先取首 Token 时间，缺少该字段时取首个可见回复时间。消耗按 CLI 提供的累计值计算增量，未对缺失的金额套用估价。

### 独立预览和 Design Mode

打开右栏 **Browser**，输入 `localhost:5173` 等本机地址，或点项目中的 HTML、Markdown、图片、PDF 和音视频文件。预览助手按需启动，支持刷新、前进后退和窗口跟随。网页仅允许同源回环资源，引用外部 CDN 的页面可能缺少样式或脚本。

在网页浮窗点「选取元素」，悬停定位组件，点击后核对元素和裁剪图，点「加入草稿」。选择器、结构、计算样式和临时 PNG 路径会回到当前工作树。没有活动 Agent 时，可先启动 Agent，再从 Browser 加入草稿。截图随 Stars 退出而清理。请在发送前检查截图和页面文本中的私密信息。

## CLI 与账户

Stars 通过独立 PTY 启动用户安装的可执行程序。登录、模型请求和订阅由各 CLI 自行处理。程序包不含这些 CLI，使用纯 Shell 无需模型账户。

| 预设 | 默认程序 | 预设 | 默认程序 |
| --- | --- | --- | --- |
| Antigravity | `agy` | Codex | `codex` |
| Claude Code | `claude` | Kimi Code | `kimi` |
| Grok | `grok` | MiniMax Code | `mcode` |
| ZCode | `zcode` | Qoder | `qoder` 或 `qodercli` |
| TRAE CLI | `traecli` | Pi | `pi` |

从 Finder 启动时，如果出现「未检测到」，在新建会话页点「配置」→「选择程序」，选择可信的可执行文件。配置时只记录路径，再次点选 Agent 才会运行。点「重置」恢复自动检测。脚本型 CLI 还需要其解释器在启动环境中可用。

程序查找顺序为保存的路径、`STARS_BIN_<大写程序名>` 环境变量、启动时的 PATH 和常用安装目录。环境变量应使用绝对路径。例如 `STARS_BIN_CODEX=/opt/homebrew/bin/codex`。Shell 会使用系统配置的默认程序。

## 常用操作

| macOS 快捷键 | 动作 |
| --- | --- |
| ⌘O / ⌘N / ⌘T | 打开项目 / 新建会话 / 启动 Shell |
| ⌘⇧J / ⌘⇧H / ⌘⇧R | 切换双视图 / 交接 / 独立审查 |
| ⌘M / Esc | 打开星阵编排 / 返回工作区 |
| ⌘⇧D / ⌘⌥⇧D | 左右 / 上下切分窗格 |
| ⌘⇧W | 将运行中的终端拆至独立窗口 |
| ⌘⇧O | 打开观星台 |
| ⌥Space | 星轨快启器，方向键和回车或数字 1–0 启动 |
| ⌘K | 搜索主机、Bot、工单、命令、会话与文件，Tab 分类，回车打开 |
| ⌘. | 切换到下一个运行中的会话 |
| ⌘\ / ⌘D | 收起或展开左侧栏 / 右侧抽屉 |
| ⌘R | 刷新文件、变更和当前预览 |
| ⌘C / ⌘V | 复制选区或预览 / 粘贴到终端，危险粘贴需确认 |
| Ctrl+C | 有选区时复制并清除选区，无选区时将组合键交给终端 |
| Shift + Page Up / Page Down | 翻阅终端滚动缓冲 |
| ⌘W / ⌘Q | 关闭当前预览或会话 / 退出应用 |

TUI 接管鼠标时可按住 Shift 拖选终端文字。若 Shell 主题使用特殊图符，可安装兼容的 Nerd Font，例如 Hack Nerd Font Mono。

## 状态、数据与边界

- **L1 终端信号**解析 OSC 133、633 和 9;4。状态取决于程序实际发出的信号。顶栏采用固定宽度的等宽数字槽位，同时显示系统 CPU 和内存用量。
- **L2 本地日志**默认识别 Codex、Claude Code、Kimi Code 和 Pi 的原生会话文件，按偏移量增量读取。可用 `STARS_<大写程序名>_LOG_DIR` 指定含兼容 JSONL 的绝对目录。需要匹配工作目录、会话标识和支持的用量字段。其余预设默认使用 L1。缺失数据保留为空，金额仅来自日志中报告的费用。同类 CLI 在同一目录同时启动时，日志归属可能有歧义，建议使用不同工作树。
- **可选本地事件**支持 Unix 数据报和 Windows 命名管道。每个 Agent 会话可从环境变量 `STARS_EVENT_SOCKET` 读取独立套接字路径。自有适配器可发送不超过 32 KiB 的 UTF-8 JSON，例如 `{"type":"tool_result","title":"Test","text":"通过","elapsed_ms":820}`。支持 tool、tool_start、tool_result、approval、diff 和 status。worker_done、heartbeat、question、waiting_user 还会进入对应任务的状态处理，完成事件可能启动下游任务。Stars 不修改第三方 CLI 的 Hook 配置。
- **本地存储**使用 SQLite WAL。默认数据库为 `~/Library/Application Support/dev.Stars.Stars/stars.sqlite3`，支持通过 `STARS_DATA_DIR` 指定其他目录。保存项目、主机绑定、配对令牌摘要、可选推送订阅、启动器路径、账号别名、会话关系、日志路径、预览地址、批注和聚合指标。移除项目会删除其本地会话、批注与用量索引，保留源文件、Worktree 和官方日志。终端滚动缓冲在内存中，Stars 不将终端输出或普通会话正文写入数据库。为支持恢复，另行保留 Run 目标、任务说明、人工指示、最近 96 条脱敏汇报、竞速元数据与验证成绩、Bot 计划与任务摘要。SOUL.md 和 MEMORY.md 在本机单独存储。移除项目索引前应暂停相关计划，自动化记录单独管理。
- **预览保护**拒绝越界路径、软链接和已知敏感文件。单个文本文件和普通补丁的预览上限为 512 KiB，文件列表上限为 20,000 项。凭证脱敏覆盖常见 API 密钥、认证头、代理账密等模式，无法识别所有自定义秘密格式。请只运行可信程序。工作树隔离代码目录，进程仍使用当前用户权限。

## 从源码构建

使用稳定版 Rust、带 Swift 编译器的 Xcode、Git 和 macOS SDK。本机验证使用 Rust 1.101.0。已有本地工具链时，可先在项目根目录执行 `source .local/env`。在其他机器上使用标准 Rust 环境即可。初次构建需下载 Cargo 依赖和 Ghostty VT 的校验版 XCFramework，后续可复用缓存。

```sh
cargo run --locked -- .
scripts/package-macos.sh --release
codesign --verify --strict --verbose=2 dist/Stars.app
```

打包脚本生成本机 ad-hoc 签名的 `dist/Stars.app`，未进行 Apple Developer ID 签名和公证。构建使用 GPUI 的运行时 Metal 着色器。无需单独安装 Ghostty 应用。

| 源码 | 责任 |
| --- | --- |
| `src/hosts.rs`、`src/cli/attach.rs` | 主机舰队与远程终端 |
| `src/remote.rs`、`mobile/`、`bridge/` | 接管 API、伴侣应用和消息通道 |
| `src/extensions.rs`、`assets/extensions/` | 主题、词典、插件清单和适配器 |
| `src/main.rs`、`src/ui/` | GPUI 原生窗口、三栏布局、输入法、命令面板、文件预览 |
| `src/engine.rs` | 后台会话管理、事件通道、快照和独立 Git 工作线程 |
| `src/pty.rs`、`src/vt.rs` | portable-pty 子进程、端口检查、Ghostty VT 状态与按键编码 |
| `src/projects.rs` | 文件索引、Git Worktree、Diff 和路径校验 |
| `src/telemetry.rs`、`src/transcript.rs` | OSC、日志解析、脱敏和 Chat 投影 |
| `src/ledger.rs`、`src/store.rs` | SQLite、账号、会话关系、分钟用量和配额 |
| `src/collaboration.rs`、`src/context.rs`、`src/notes.rs` | 交接包、事件、文件引用与行级批注 |
| `src/cli.rs`、`src/jobs.rs`、`src/recipe.rs` | 命令行、IPC、运行回执与初始化配方 |
| `src/runs.rs`、`src/bots.rs`、`src/race.rs`、`src/integrations.rs` | 调度、星使、竞速与任务来源 |
| `src/preview.rs`、`preview/`、`build.rs` | 独立 Swift AppKit / WebKit 助手、媒体预览及 Design Mode |

## 验证

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# 已安装 Codex 时，可另跑真实程序的本地版本查询
cargo test --locked local_codex_version_in_terminal -- --ignored --nocapture
# macOS 发布包内的真实离屏 WebKit 页面与截图测试
dist/Stars.app/Contents/Helpers/StarsPreview --self-test --offscreen
```

在 macOS 上使用发布包运行包含 WebKit 与本机 Codex 版本检查的完整测试。需先完成打包和安装 Codex。

```sh
STARS_TEST_CLI="$PWD/dist/Stars.app/Contents/MacOS/Stars" \
STARS_TEST_PREVIEW="$PWD/dist/Stars.app/Contents/Helpers/StarsPreview" \
cargo test --locked --offline -- --include-ignored
```

本机 macOS arm64 共通过 115 项测试。覆盖旧库升级、十个 PTY、中文输入、窗格与副窗移交、DAG 与决策门禁、竞速采纳、计划与收件箱、授权配方、本地 Webhook、临时 Git 仓库及真实离屏 WebKit 截图。回环监听和 Unix socket 需要运行环境允许本机通信。Codex 只进行版本查询，多 Agent 任务使用本地替身。

GPUI 界面使用测试窗口，未在可见桌面逐项复核跨显示器拖动、窗口遮挡或鼠标悬停。第三方 API 使用离线样例验证，未通过真实模型、任务平台账号或远端 PR 写操作验收。Linux、Windows 和 120 Hz 性能尚未实机验证。
