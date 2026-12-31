# Stars · v0.3 Beta

Stars 把本地 Shell 和多个 CLI Agent 放进同一个原生桌面窗口。可以在左栏切换会话，在中间操作终端，在右侧查看文件和 Git 变更。工作范围依据《Stars 功能设计文档》5.2 的第一、第二阶段，布局参考《Stars UI 设计文档》第 3、4 节和 [One](https://one.stormzhang.com/)。

## 第一次打开

当前发布包面向 Apple Silicon，构建目标为 macOS 13.0 及以上。双击 `dist/Stars.app`，或在项目根目录执行以下命令。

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

## Beta 操作指南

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
| ⌘⇧O | 打开观星台 |
| ⌥Space | 星轨快启器，方向键和回车或数字 1–0 启动 |
| ⌘K | 搜索命令、会话、项目与文件，方向键选择，回车打开 |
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
- **可选本地事件**支持 Unix 数据报。每个 Agent 会话可从环境变量 `STARS_EVENT_SOCKET` 读取独立套接字路径。自有适配器可发送不超过 32 KiB 的 UTF-8 JSON，例如 `{"type":"tool_result","title":"Test","text":"通过","elapsed_ms":820}`。支持 tool、tool_start、tool_result、approval、diff 和 status。接口只接收展示事件，不能执行命令。Stars 不修改第三方 CLI 的 Hook 配置。
- **本地存储**使用 SQLite WAL。默认数据库为 `~/Library/Application Support/dev.Stars.Stars/stars.sqlite3`，支持通过 `STARS_DATA_DIR` 指定其他目录。保存项目、启动器路径、账号别名、会话关系、日志路径、预览地址、批注和聚合指标。移除项目会删除其本地会话、批注与用量索引，保留源文件、Worktree 和官方日志。终端滚动缓冲在内存中，Stars 不把提示词、对话正文或终端输出写进数据库。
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
| `src/main.rs`、`src/ui/` | GPUI 原生窗口、三栏布局、输入法、命令面板、文件预览 |
| `src/engine.rs` | 后台会话管理、事件通道、快照和独立 Git 工作线程 |
| `src/pty.rs`、`src/vt.rs` | portable-pty 子进程、端口检查、Ghostty VT 状态与按键编码 |
| `src/projects.rs` | 文件索引、Git Worktree、Diff 和路径校验 |
| `src/telemetry.rs`、`src/transcript.rs` | OSC、日志解析、脱敏和 Chat 投影 |
| `src/ledger.rs`、`src/store.rs` | SQLite、账号、会话关系、分钟用量和配额 |
| `src/collaboration.rs`、`src/context.rs`、`src/notes.rs` | 交接包、事件、文件引用与行级批注 |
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

本机通过 49 项默认测试及 1 项可选 Codex 测试。覆盖旧库升级、GPUI 视图切换、审查回传、批注、账号隔离、配额、年度统计、预览检查和原生日志解析。默认测试在临时目录创建仓库和 SQLite 索引，用测试程序并发运行十个真实 PTY，验证工作目录、中文输入、终端尺寸、切换和退出。端口测试会短暂监听随机的本机回环地址，检查子进程监听与无关端口的区分。可选测试仅在临时 `CODEX_HOME` 中执行 `codex --version`，通过 Ghostty VT 读取版本文本。

本次验证覆盖 macOS arm64。GPUI 使用测试窗口，预览助手通过离屏 WebKit 验证实际 DOM、样式与 PNG 裁剪。尚未在可见桌面逐项复核窗口跟随和鼠标悬停效果，未进行十家真实账号在线调用、其他平台实机验证或 120 Hz 基准。大规模编排、跨窗口 PTY 迁移和远程接管属于功能文档后续阶段。
