[← 返回项目首页](../README.zh-CN.md) · [English](workspace.en.md)

# Stars 工作台指南

[设置](#桌面设置) · [会话与工作树](#会话与工作树) · [接入 CLI](#接入-cli) · [开发与审阅](#开发与审阅) · [命令行](#命令行与自动化) · [快捷键](#常用操作) · [本地数据](#本地数据) · [验证](#验证)

## 会话与工作树

1. 按 **⌘O** 选择工作目录。普通文件夹可直接使用 Shell、Agent 和文件预览。Git 项目还会展示分支、工作树和文件变更。
2. 按 **⌘T** 启动 Shell，或按 **⌘N** 选择带绿点的 CLI。按 **⌘.** 在运行中的会话间轮换，切换不会终止后台任务。
3. 要让两个 Agent 独立改动同一个仓库，可在启动页点「新建工作树」，输入 `feature_a`。Stars 从当前 HEAD 新建分支 `wt/feature_a` 和同级目录 `<仓库名>-wt-feature_a`，并切到新目录。原工作区未提交的修改留在原处。仓库须已有提交，名称限 1 至 64 位英文字母、数字、短横线或下划线。
4. 按 **⌘D** 展开右侧抽屉，在「文件」中打开文件，或在「变更」中查看暂存、未暂存和未跟踪的变更。按 **Esc** 关闭预览，按 **⌘R** 立即刷新。

主窗口在前台时，Stars 会定期检查当前项目的分支、工作树、文件列表和变更统计。通常每 6 秒左右检查一次，扫描较慢时会延长间隔。切回主窗口会立即检查。只读文件和 Diff 预览也会跟随更新，正在编辑或选取文本时会保留当前内容。

### 快速启动 Agent

按 **⌥Space** 或点击会话栏的 **＋** 打开「快速启动 Agent」。在底部选择账号或切换工作树，返回后会保留原来的搜索词和选中项。

- 移动鼠标或按 **←**、**→** 沿星轨切换。点击中央星星或按 **回车** 启动，也可以直接点击 Agent 图标或名称。
- 直接输入名称或 CLI 命令名进行搜索。按 **⌘K** 聚焦搜索框，按 **⌘退格** 清空。没有匹配项时无法启动。
- 点击左上角页码或按 **Page Up / Page Down** 翻页。搜索和方向键可跨页选择。
- 未进入搜索时，按第一页图标旁的 **1–9** 或 **0** 直接启动。未检测到对应 CLI 时，Stars 会打开程序配置。按 **Esc** 返回或关闭弹窗。

### 编辑文本文件

在「文件」中打开文本文件，点预览栏的铅笔图标开始编辑。按 **⌘S** 保存，Windows 和 Linux 使用 **Ctrl+S**。如果其他程序已修改文件，Stars 会停止保存，保留编辑草稿和磁盘上的版本。「变更」仅供审阅。要修改工作区版本，请从「文件」打开同一文件。

切换文件时，Stars 会在内存中保留未保存的编辑。再次打开该文件可继续编辑。按 **Esc** 关闭时，如有未保存的修改，Stars 会提示确认。退出应用前请保存需要保留的内容。

### 选取和复制代码

「文件」和「变更」自动为支持的语言启用语法高亮，其余文件显示为纯文本。拖动底部或右侧滚动条查看长行和长文件。按住 **Shift** 滚动鼠标滚轮可横向移动，分栏视图两侧同步滚动。

拖动鼠标选取文本，双击选词，三击选中整行。按住 **Shift** 再点击可扩展选区。在分栏视图中，每次只能选取一侧的文本。

按 **⌘A** 全选，按 **⌘C** 复制选区。未选中文本时，**⌘C** 会复制整份预览。

选中当前项目中正在运行的 Agent，在「文件」「变更」或终端中选取文本。点选区旁的浮动图标即可追加到该 Agent 的对话草稿。请核对内容，移除密钥等私密信息后再发送。

### 切换侧栏模式

工作区顶部和侧栏底部的按钮图标相同，作用不同。

- 点击**顶部按钮**进入沉浸模式，隐藏整个左侧栏。再次点击可恢复完整侧栏及之前的宽度。默认快捷键为 `⌘\`，Windows 和 Linux 上为 `Ctrl+\`。可在「设置 → 快捷键 → 切换沉浸模式」中更改。
- 点击**底部按钮**可在完整侧栏和 56 px 宽的图标栏之间切换。点击图标栏中的 Agent 可直接切换会话，侧栏保持紧凑。

点击项目名左侧的箭头，可一起收起或展开「文件与变更」「新建工作树」和该项目的所有 Agent 会话。收起项目后，Agent 继续运行，底部计数包含已收起的会话。点击项目名可打开项目。

「账号与配额」和「设置」固定在侧栏底部。展开时，它们依次位于侧栏切换按钮右侧，切到图标栏后则排列在该按钮下方。

沉浸模式下，鼠标悬停在窗口左缘的色条上或点击色条可打开「会话速览」。青色表示正在运行、思考或输出，琥珀色表示等待输入、执行失败或建议交接会话，绿色表示空闲或已完成。速览只列出进程仍在运行的会话。没有这类会话时，左缘不显示色条。

点击会话即可切换并保持沉浸模式。移开鼠标或按 **Esc** 可关闭速览，点击「展开侧栏」可回到完整侧栏。

### 调整侧栏宽度

拖动左侧栏的右边缘或右侧抽屉的左边缘即可调整宽度。双击分隔线可单独恢复默认值。主页与设置页共用左侧栏宽度，默认为 260 px，可调范围为 200–400 px。右侧抽屉各标签共用宽度，默认为 340 px，可调范围为 260–600 px。

默认情况下，Stars 根据窗口宽度选择完整侧栏或图标栏。窗口较小时，Stars 会限制面板宽度，必要时让抽屉浮在工作区上方。放大窗口后会恢复之前的宽度。设置页始终显示完整导航。开启「启动时恢复上次工作区」后，重启也会保留手动选择的模式和宽度。

### 分屏与独立窗口

按 **⌘⇧D** 在右侧切分，按 **⌘⌥⇧D** 在下方切分。优先显示尚未入屏的运行中会话。没有可用会话时会出现启动页，此时可新建会话。也可将运行中会话的侧栏标签或顶部图标拖至窗格四边，在高亮位置松手。点击其他窗格会把输入焦点和项目检视器切到该会话。文件、代码变更、对话记录与终端输出可并排查看。

按 **⌘⇧W** 或拖动标签到主窗之外，将当前终端拆到新窗口。在副窗里仍可使用终端、中文输入、滚动和复制粘贴。副窗点「移回主窗」、关闭副窗或在主窗重新选择该会话即可收回。底层进程由统一引擎保有，移动视图不会重启进程。**⌘W** 在多窗格时收起当前窗格。需要终止进程时请使用侧栏会话关闭按钮并核对端口提示。

### 关闭、隐藏和重启

关闭运行中的会话前，Stars 检查关联子进程的 TCP 监听端口。选「保持后台运行并隐藏」会隐藏当前会话，关闭整个窗口时会最小化窗口。选「终止并关闭」会结束对应进程，未保存的进程状态将丢失。已脱离进程树的独立服务可能无法检测。

退出后重新打开，历史会话显示为「已停止」。有可用日志时，点击「已停止 · 查看历史」可先回看对话。重新启动会在原目录创建新进程并开始新的用量计数。对话续接由相应 CLI 管理。单独关闭会话会移除该条索引。移除项目保留磁盘目录、Git 分支和工作树。

## 桌面设置

点击左侧栏底部的齿轮图标打开设置。沉浸模式下，齿轮移至顶栏右侧。也可以按 **⌘,**（macOS）或 **Ctrl+,**（其他桌面系统）打开设置。按 **⌘F** 或 **Ctrl+F** 搜索设置项或 Agent 名称，用方向键和回车选择。**Esc** 依次收起选择器、退出搜索、返回工作区。

![Stars 通用设置中的主题、语言、界面字体和终端字体预览](images/settings-zh.png)

- **通用**提供 16 套内置主题和 6 种界面语言。选择[跟随系统](images/settings-system-zh.png)后，可分别指定浅色和深色主题。界面和终端可独立选择字体与字号。修改自动保存在本机，恢复通用默认值会保留账号、快捷键、扩展授权及 CLI 路径。
- **启动与退出**可恢复上次在前台打开的项目和侧栏布局。启动时明确指定的目录优先，历史会话仍需手动启动。即使关闭常规退出确认，检测到监听端口或检查失败时仍会提示。
- **终端与会话**可选择默认 Shell、光标样式、选中即复制和输入时滚动到底部。滚动缓冲区上限仅对新会话生效。
- **Agent 与 CLI**可设置 Agent 启动器的默认选项、程序路径和启动参数。参数使用 JSON 字符串数组，例如 `["--model","example"]`。只在手动新建本地会话时逐项传入程序，请勿填写密钥。Windows 用户需选择独立可执行文件才能使用自定义参数。
- **账号与配额**管理会话账号与预算。**通知**可开关任务完成、审批提醒和系统提示音，提醒仅在应用内显示。**快捷键**支持重新录制 18 项操作，发生冲突时可交换键位。
- **[扩展](extensions.md)** 包含「已安装」和「插件市场」两个标签页，均可搜索。在「插件市场」导入本地清单、安装或更新扩展。在「已安装」查看权限、启用、停用或卸载扩展，也可应用第三方主题和语言包。启用的检视面板可从工作区右侧抽屉打开。
- **[移动端连接](remote.md)** 可开关远程访问服务、生成一次性配对码和查看已配对设备。要移除设备，点击「取消设备授权」，再点击「确认撤销」。
- **隐私与安全**可打开数据目录、关闭新会话的 CLI 日志读取和查看扩展权限。**关于 Stars**提供版本信息、GitHub 发布页和依赖许可清单。

在[通用 → 界面语言](images/languages-zh.png)中，可按国旗和语言原名找到简体中文、Français、English、日本語、한국어 和 Deutsch。输入语言名称或代码（如 `fr` 或 `de`）可筛选列表。用 ↑ 和 ↓ 移动，按 Enter 切换，按 Esc 取消。选择「跟随系统」时，Stars 采用系统语言列表中首个支持的语言，没有匹配项时使用英语。切换语言不会重启会话，终端输出、代码和草稿保持原文。

在 **通用 → 背景效果** 中点击预览图，为整个工作区选择一种背景。可选点阵、流星、满天闪星、雨夜、星轨、萤火、光斑、极光或电子噪声。默认启用「满天闪星」，强度为 25%。背景配色随主题调整，终端文字和变更内容保持清晰。

「电子噪声」在背景上均匀铺开细密的单色颗粒。每个像素的明暗随机变化，颗粒留在原位，不会漂移。

拖动「效果强度」滑块可在 0% 到 100% 之间调节。开启「减少动态效果」可保留静态背景，同时停用侧栏双星 Logo、侧栏切换、状态环和贴边色条的动画。关闭「背景效果」总开关只会隐藏背景，再次开启时会恢复之前的选择。

在**通用 → 字体**中可调整整套界面字号。正文默认为 13 px，行高 18 px。页面标题、模块标题、说明和小标签分别为 20、15、12 和 11 px。这些层级随正文一起调整。界面优先使用本机的 Inter，缺少时使用系统字体。代码、快捷键和实时数字使用等宽字体。终端可单独设置字体和字号，默认字号为 13 px，行高为 20 px。

桌面偏好存放在 Stars 数据目录的 `preferences.json`，配色、语言和扩展授权共用 `extensions.json`。程序路径、账号预算和上次在前台打开的项目保存在本地数据库。如果配置文件读取失败，Stars 会保留原文件，修复后重启即可。

## 接入 CLI

Stars 为交互式 CLI 启动独立 PTY，通过 ACP 连接 DeepSeek Harness。登录、模型请求和订阅由各 CLI 自行处理。程序包不含这些 CLI，使用纯 Shell 无需模型账户。

| 预设 | 默认程序 | 预设 | 默认程序 |
| --- | --- | --- | --- |
| Antigravity | `agy` | Codex | `codex` |
| Claude Code | `claude` | Kimi Code | `kimi` 或 `kimi-code` |
| Grok | `grok` | MiniMax Code | `mcode` |
| ZCode | `zcode` | Qoder | [国际版](https://docs.qoder.com/cli/installation) `qoder` 或 `qodercli`<br>[国内版](https://docs.qoder.cn/cli/installation) `qodercn`、`qoderclicn` 或 `qoder-cn` |
| TRAE CLI | `traecli` | Pi | `pi` |
| [OpenCode](https://opencode.ai/docs/cli/) | `opencode` | Cursor CLI | `cursor-agent` / `agent` |
| [Qwen Code](https://github.com/QwenLM/qwen-code) | `qwen` | [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness/tree/master/packages/acp/acp) | `dsh --profile acp` |

Cursor CLI 的两个命令共用 `STARS_BIN_CURSOR_AGENT`。自动检测只接受能识别为 Cursor 的 `agent`，避免打开同名程序。

**DeepSeek Harness** 需要支持 ACP 的官方 `dsh`。请先在 Harness 中配置模型。Stars 自动传入 `--profile acp`，手动配置时只选择可执行文件。自定义包装脚本可以通过 `STARS_BIN_DSH` 指定绝对路径。自动检测会排除同名的分布式 Shell。

- 在终端或对话中输入问题，按 **Ctrl+C** 取消当前请求。需要审批时，在终端核对操作，手动键入 `/allow` 并回车可允许一次，直接回车则拒绝。对话消息和粘贴均不能代为授权。
- 直接 SSH 连接要求已信任主机并可免交互登录。Docker 在 `/workspace` 中运行。自定义云启动器自行处理 `dsh`。

Qoder 的两个版本共用一个入口。Stars 同时检测两版，优先使用国际版，国际版不可用时自动选择国内版。手动选择的程序或 `STARS_BIN_QODER` 会覆盖自动选择。要恢复自动选择，请点击「重置路径」，并清除已设置的 `STARS_BIN_QODER`。

桌面端和移动端共用一套内置图标，详见 [Agent 图标与官方来源](agent-icons.md)。

打开 **设置 → Agent 与 CLI** 可查看本机检测结果和实际程序路径。安装或更新 CLI 后点「重新检测」。检测只检查文件和执行权限，不会启动 Agent 或验证登录状态。

- **仅桌面版** 表示发现了桌面应用，当前环境中还找不到可用的 CLI。以 Kimi Code 为例，可按[官方说明](https://www.kimi.com/code/docs/kimi-code-cli/guides/getting-started.html)安装 CLI。脚本型程序还需要对应的解释器。
- **未检测到** 时，可展开 Agent，点「选择程序」指定可信的可执行文件。点「重置路径」可清除手动选择。
- **路径无效** 时，请重新选择程序、重置路径或修正对应的环境变量。指定路径失效时，Stars 会停止查找，避免启动其他版本。

Stars 依次检查手动指定的路径、`STARS_BIN_<ID>` 环境变量、启动时的 `PATH` 和常用安装目录。环境变量使用绝对路径，Kimi Code 的两个命令共用 `STARS_BIN_KIMI`。自动查找覆盖常见的 Node 版本管理器、uv 和各 Agent 的独立安装目录。即使从 Finder 启动，也会查找 Gemini 应用包内的 `agy`。SSH 和 Docker 会在目标环境的 `PATH` 中查找命令及别名。Shell 使用系统默认程序。

### 账号与预算

- 「默认」继承系统环境。在启动页或左栏账号图标可新建独立账号。每个账号和 Agent 都有单独的 HOME、XDG、临时目录和 CLI 配置，不复制原有密钥。切换只影响后续启动。首次使用请在官方 CLI 内登录。这样做隔离配置文件与继承环境，不能替代系统用户权限隔离。使用系统钥匙串的 CLI 仍可能共用系统凭据。
- 顶栏和配额卡优先展示日志公开的 5 小时与 7 天用量。缺失时可在账号页填写两个用空格分隔的非负整数，分别设置每个 Agent 的 5 小时与 7 天本地 Token 预算。填 `0` 关闭对应预算。带星号的用量为按分钟统计的本地滚动值，倒计时表示最早一批用量释放的时间。未提供的费用和配额显示为横线。

### 用量与监控

- 按 **⌘⇧O** 或点击左侧「用量与监控」。按 1–6 切换概览、今天、昨天、7 天、30 天、1 年，T / C / S 切换 Token、费用和会话，R 刷新，Esc 返回。点击 Agent、项目、账号或模型筛选框可打开独立滚动的列表，图表位置保持不变。用 ↑ 和 ↓ 移动，按 Enter 选中，按 Esc 收起列表。点击热力图或柱图查看单日模型明细。当前配额独立于历史日期。可复制年度用量报告。
- 页面底部的**系统资源**用四张图分别显示 CPU 用量、内存用量、网络下载与上传速率，以及系统盘读写速率。可切换最近 1 分钟或 5 分钟。将鼠标悬停在任意曲线上，四张图会同步显示该时刻的数值。Stars 约每 1.5 秒采样一次，网络速率汇总所有非回环接口，系统盘已用和总容量约每 30 秒更新一次。缺少数据时显示「—」。采样记录仅保存在内存中，不受用量周期和筛选条件影响，也不会发起额外的 SSH 请求。
- 统计从 Beta 建立用量记录时开始。旧会话没有可靠时间戳，保留旧指标，不把历史用量记到升级当天。成功率以记录到的进程退出状态为依据。响应时间优先取首 Token 时间，缺少该字段时取首个可见回复时间。消耗按 CLI 提供的累计值计算增量，未对缺失的金额套用估价。

## 开发与审阅

### 终端、对话和提示词历史

- 选中运行中的 Agent，按 **⌘⇧J** 切换终端和对话。宽度足够时，点分栏图标并排查看。两个视图连接同一个 PTY，输入焦点跟随点击位置。Shell 保留在终端内操作。
- 对话视图显示消息、可展开的工具记录、代码变更和待审批提示。需要审批时在原生终端核对当前请求，避免把确认输入发给过时的提示。缺少结构化日志时，对话视图显示实时终端画面。
- **Enter** 发送，**Shift+Enter** 换行。输入 `@` 搜索项目文件，`@#` 搜索声明，按 Tab 选取第一条。符号检索优先处理变更文件，有扫描上限。可拖入本地文件或点加号引用图片、PDF 与代码文件。实际发送的是路径引用，是否读取附件由 CLI 决定。中文输入和系统听写走 macOS 文本输入接口。
- 右侧「提示词历史」按时间倒序列出当前可读的指令，点「填回」或复制后可修改。草稿按会话保存在内存中。终端写入失败时保留草稿，写入成功仅表示 PTY 接收了输入。

### 会话交接、分支会话和跨 Agent 审查

1. 在来源会话中按 **⌘⇧H** 进行会话交接，或按 **⌘⇧R** 发起跨 Agent 审查。选择另一款已安装 CLI，或启动同一款 CLI 的独立进程。新会话使用当前选择的账号，原进程保留。若没有可解析的回复，交接前可以在终端选中结论。
2. 新会话的草稿包含工作区、变更文件和任务。交接摘要还会带上可用的最新答复、待验证事项、未决批注。检查并编辑后发送。跨 Agent 审查模板会要求只读审查，实际文件权限由目标 CLI 与操作系统决定。
3. 在审查子会话中点击「发回审查报告」，将最新回复或终端选区加入父会话的草稿，核对后再发送。左栏用缩进和会话编号标明交接、审查和分支关系。
4. 「分支会话」可用已有上下文新建关联会话，也可以在支持该功能的 CLI 中填入 `/fork`。关联会话默认共用工作树，不会自动创建 Git 分支。需要隔离文件时，请先新建工作树。

### 为变更添加批注

在「变更」中选文件，选择「统一视图」或「分栏视图」，点击增删行的行号或旁边的 **+** 添加批注。右侧列表支持定位、修改、选择、解决和重开。选中同一工作树下正在运行的 Agent，勾选批注后点「发送给 Agent 修复」，检查对话草稿再发送。只有成功写入 PTY 的批注会进入跟踪。刷新时按原增删行内容是否仍在变更中判定自动解决，结果需由审阅人复核。

### 独立预览和设计模式

在 macOS 上打开右栏「浏览器」，输入 `localhost:5173` 等本机地址，或点项目中的 HTML、Markdown、图片、PDF 和音视频文件。预览助手按需启动，支持刷新、前进后退和窗口跟随。网页仅允许同源回环资源，引用外部 CDN 的页面可能缺少样式或脚本。

在网页浮窗点「选取元素」，悬停定位组件，点击后核对元素和裁剪图，点「加入草稿」。选择器、结构、计算样式和临时 PNG 路径会回到当前工作树。没有活动 Agent 时，可先启动 Agent，再从「浏览器」加入草稿。截图随 Stars 退出而清理。请在发送前检查截图和页面文本中的私密信息。

## 命令行与自动化

### 使用 Stars 命令

桌面应用和 CLI 共用一个可执行程序。先按[首页步骤](../README.zh-CN.md)运行或打包，再在另一个终端进入源码仓库根目录。选择与你的启动方式对应的路径。

```sh
# 使用 cargo run 启动时
export PATH="$PWD/target/debug:$PATH"

# 使用本地打包的 Stars.app 时，改用下面这行
# export PATH="$PWD/dist/Stars.app/Contents/MacOS:$PATH"
stars --version
stars --help
stars status
stars run status
stars bot list
stars schedule list
```

若已将应用移至「应用程序」，路径为 `/Applications/Stars.app/Contents/MacOS`。在区分大小写的文件系统中，包内可执行程序名为 `Stars`，请保留大写或在自己的 PATH 中配置小写软链。

以下两条命令均在目标仓库执行。**第一条会创建工作树，并使用已登录的账号向 Codex 发送真实任务。** 第二条需要本地开发服务器正在运行，返回的截图为临时 PNG 文件，随桌面实例退出清理。

```sh
stars worktree create --name docs-review --agent codex --prompt '只读检查文档和实际参数是否一致'
stars preview open http://localhost:3000 --screenshot
```

Unix 使用用户私有套接字，Windows 使用本机命名管道。一个数据目录由一个桌面实例或守护进程拥有调度器。Stars 内的 Agent 会收到 `STARS_CLI`、`STARS_SESSION_ID`、`STARS_EVENT_SOCKET` 和 `STARS_CONTROL_SOCKET`。使用 `stars worker heartbeat '45% 已完成接口检查'`、`stars worker question '需要确认的问题'`、`stars worker done '核验结果'` 回报。自动化任务要求 CLI 允许该调用。终端写入成功不能证明模型已接受任务，首次登录、仓库信任和 CLI 自身的权限确认仍需人工处理。如果在首次自动输入前操作终端，Stars 会取消这次自动输入。

### stars.yaml 项目初始化配置

可在原仓库根目录创建下面的 `stars.yaml`。所有字段均可省略。示例会共享文件与依赖目录，请按仓库实际情况删减，特别注意共享凭证和依赖带来的权限与并发风险。

```yaml
symlinks:
  - .env
  - node_modules
port: true
setup:
  - [npm, run, prepare]
```

从原仓库根目录在独立终端执行 `stars recipe show`，核对原文件、脚本和输出指纹。使用 `stars recipe trust <完整指纹>` 授权，使用 `stars recipe revoke` 撤销。首次使用或配置内容改变时，Stars 只创建普通工作树，跳过未授权的初始化步骤。授权绑定原项目真实路径和文件内容，预热脚本引用的项目代码仍需自行审阅。

- 共享项仅允许仓库顶层普通文件或目录，禁止嵌套路径、现有软链和 .git。目标已存在时保留原文件并报告错误。
- `port` 为本次运行中的新工作树选择不同的本机端口，通过 `PORT` 传入预热命令和会话。端口不持续占用，启动开发服务器时仍需处理其他程序抢占。
- `setup` 是按顺序执行的程序与参数数组，不隐式展开 Shell 语法。单条超时 120 秒。失败时保留已创建的工作树，并提示检查目录。「方案对比」「任务编排」「外部任务」创建的工作树和普通 Git 工作树共用同一套初始化配置。

### 运行与权限

调度在桌面端或守护进程运行时生效。退出后未完成的编排需检查状态再恢复。人工审批在分配任务前生效，既有进程仍按本机账号权限执行。工作树、账号隔离和 CLI 来源标记无法约束同一系统用户下的恶意程序。请只为可信仓库和已核验的任务启用自动化。移动端审批见[移动端连接说明](remote.md)。

## 常用操作

| macOS 快捷键 | 动作 |
| --- | --- |
| ⌘, / ⌘F | 打开设置 / 在设置中搜索 |
| ⌘O / ⌘N / ⌘T | 打开项目 / 新建会话 / 启动 Shell |
| ⌘⇧J / ⌘⇧H / ⌘⇧R | 切换终端与对话 / 会话交接 / 跨 Agent 审查 |
| ⌘M / Esc | 打开任务编排 / 返回工作区 |
| ⌘⇧D / ⌘⌥⇧D | 左右 / 上下切分窗格 |
| ⌘⇧W | 将运行中的终端拆至独立窗口 |
| ⌘⇧O | 打开用量与监控 |
| ⌥Space | [快速启动 Agent](#快速启动-agent)，输入名称搜索或按数字键直接启动 |
| ⌘K | 快速搜索项目、运行环境、会话、任务助手、已加载的工单和命令。Tab 切换分类，回车打开 |
| ⌘. | 切换到下一个运行中的会话 |
| `⌘\` / ⌘D | [切换沉浸模式](#切换侧栏模式) / 收起或展开右侧抽屉 |
| ⌘R | 刷新文件、变更和当前预览 |
| ⌘S / ⌘Z / ⌘⇧Z | 在文件编辑器中保存、撤销或重做 |
| ⌘A | 全选预览文本，分栏时只选中当前一侧 |
| ⌘C / ⌘V | 复制选区或预览 / 粘贴到当前编辑器或终端，终端中的危险粘贴需确认 |
| Ctrl+C | 有选区时复制并清除选区，无选区时将组合键交给终端 |
| Shift + Page Up / Page Down | 翻阅终端滚动缓冲 |
| ⌘W | 副窗中移回主窗，多窗格中收起当前窗格，单窗格中关闭预览或当前会话 |
| ⌘Q | 请求退出应用，检查运行中的会话 |

**⌘K** 可搜索当前项目已加载的 GitHub、Linear、Jira 工单、PR 审查与 CI 记录。输入关键词后会匹配文件，用 `@` 前缀可限定为任务助手。

在工作区按 **⌘K** 打开「快速搜索」，可直达扩展管理或插件市场，也可按名称查找已启用的扩展工具。每次运行都需要确认，结果显示在「设置 → 扩展」。

TUI 捕获鼠标输入时可按住 Shift 拖选终端文字。若 Shell 主题使用特殊图符，可安装兼容的 Nerd Font，例如 Hack Nerd Font Mono。

## 状态、数据与边界

- **L1 终端信号**解析 OSC 133、633 和 9;4。状态取决于程序实际发出的信号。顶栏采用固定宽度的等宽数字槽位，同时显示系统 CPU 和内存用量。
- **L2 本地日志**默认识别 Codex、Claude Code、Kimi Code 和 Pi 的原生会话文件，按偏移量增量读取。可用 `STARS_<大写程序名>_LOG_DIR` 指定含兼容 JSONL 的绝对目录。需要匹配工作目录、会话标识和支持的用量字段。DeepSeek Harness 在运行期间通过 ACP 接收消息和工具状态。其余预设默认使用 L1。缺失数据保留为空，金额仅来自日志中报告的费用。同类 CLI 在同一目录同时启动时，日志归属可能有歧义，建议使用不同工作树。
- **可选本地事件**支持 Unix 数据报和 Windows 命名管道。每个 Agent 会话可从环境变量 `STARS_EVENT_SOCKET` 读取独立套接字路径。自有适配器可发送不超过 32 KiB 的 UTF-8 JSON，例如 `{"type":"tool_result","title":"Test","text":"通过","elapsed_ms":820}`。支持 tool、tool_start、tool_result、approval、diff 和 status。worker_done、heartbeat、question、waiting_user 还会进入对应任务的状态处理，完成事件可能启动下游任务。Stars 不修改第三方 CLI 的 Hook 配置。

### 本地数据

Stars 使用 SQLite WAL。默认数据库为 `~/Library/Application Support/dev.Stars.Stars/stars.sqlite3`，可通过 `STARS_DATA_DIR` 指定其他目录。

- 数据库保存项目、运行环境绑定、配对令牌摘要、可选推送订阅、启动器路径、账号别名、会话关系、日志路径、预览地址、批注和聚合指标。
- 终端滚动缓冲保存在内存中。Stars 不将终端输出或普通会话正文写入数据库。各 CLI 可能自行保留日志。
- 为支持恢复，Stars 另行保存编排的任务目标、任务说明、人工指示、最近 96 条脱敏汇报、方案对比元数据与验证成绩、助手的自动化规则与任务摘要。`SOUL.md` 和 `MEMORY.md` 在本机单独存储。
- **移除项目之前，请先暂停相关自动化。** 移除项目会清除本地会话、批注和用量索引，保留源文件、Git 分支、工作树与 CLI 日志。自动化记录单独管理。

### 预览与权限

文件列表最多显示 20,000 项。「文件」可预览和编辑不超过 512 KiB 的 UTF-8 文本。「变更」中单个工作区文件及其补丁各限 2 MiB。

文件预览拒绝越界路径、软链接和已知敏感文件。只读文件和经过脱敏的文本无法编辑。凭证脱敏覆盖常见 API 密钥、认证头、代理账密等模式，无法识别所有自定义秘密格式。请只运行可信程序。工作树隔离代码目录，进程仍使用当前用户权限。

## 源码索引

桌面端和守护进程共用一个后台引擎。GPUI 将操作转换成 `Command`，引擎线程按顺序处理命令并发出 `Update`。主窗持有事件任务，在前台更新界面状态，再按会话 ID 把终端帧转给副窗。关闭副窗时，主窗接回对应会话，PTY 继续运行。

添加工作台操作时，从 `ui/actions.rs` 和对应功能页开始。需要后台处理的操作在 `engine/protocol.rs` 定义消息，在 `engine/router.rs` 分发，并在 `ui/events.rs` 接收结果。共享数据类型独立于 GPUI 和 SQLite。任务调度与存储层可在无桌面配置下单独测试。

| 源码 | 用途 |
| --- | --- |
| [main.rs](../src/main.rs)、[ui/application.rs](../src/ui/application.rs)、[ui/lifecycle.rs](../src/ui/lifecycle.rs) | 命令行分发、GPUI 启动与窗口生命周期 |
| [agents.rs](../src/agents.rs)、[session.rs](../src/session.rs)、[ledger.rs](../src/ledger.rs)、[redaction.rs](../src/redaction.rs) | Agent 预设、程序路径、会话与用量类型、公共脱敏规则 |
| [ui/mod.rs](../src/ui/mod.rs)、[ui/actions.rs](../src/ui/actions.rs)、[ui/events.rs](../src/ui/events.rs)、[ui/sessions.rs](../src/ui/sessions.rs) | 工作台状态、操作分发、后台事件与会话选择 |
| [ui/components.rs](../src/ui/components.rs)、[ui/layout/](../src/ui/layout/)、[ui/panes/](../src/ui/panes/)、[ui/input/terminal.rs](../src/ui/input/terminal.rs) | 共享组件、响应式布局、分屏与副窗、终端渲染 |
| [ui/dialog.rs](../src/ui/dialog.rs)、[ui/chat.rs](../src/ui/chat.rs)、[ui/inspector.rs](../src/ui/inspector.rs) | 弹窗状态、对话草稿、文件树与差异预览 |
| [engine.rs](../src/engine.rs)、[engine/protocol.rs](../src/engine/protocol.rs)、[engine/router.rs](../src/engine/router.rs)、[engine/reactor.rs](../src/engine/reactor.rs) | 引擎状态、命令与事件协议、路由与定时任务 |
| [engine/lifecycle.rs](../src/engine/lifecycle.rs)、[engine/terminal.rs](../src/engine/terminal.rs)、[engine/delivery.rs](../src/engine/delivery.rs) | 会话进程、终端帧订阅、消息投递和回执 |
| [pty.rs](../src/pty.rs)、[pty/process.rs](../src/pty/process.rs)、[vt.rs](../src/vt.rs) | PTY 输入输出、进程树、监听端口与 Ghostty VT 状态 |
| [projects.rs](../src/projects.rs)、[projects/edit.rs](../src/projects/edit.rs)、[engine/project.rs](../src/engine/project.rs) | 文件索引、编辑与保存、Git 工作树、差异和后台扫描 |
| [telemetry.rs](../src/telemetry.rs)、[telemetry/](../src/telemetry/)、[transcript.rs](../src/transcript.rs) | 终端信号、日志定位、增量读取、用量计算和对话消息 |
| [store.rs](../src/store.rs)、[store/schema.sql](../src/store/schema.sql)、[store/sessions.rs](../src/store/sessions.rs)、[store/profiles.rs](../src/store/profiles.rs)、[store/usage.rs](../src/store/usage.rs) | SQLite 表结构、会话关系、账号、配额与分钟用量 |
| [runs/scheduler.rs](../src/runs/scheduler.rs)、[runs/state.rs](../src/runs/state.rs)、[bots/dispatch.rs](../src/bots/dispatch.rs)、[race/](../src/race/)、[integrations.rs](../src/integrations.rs) | 任务编排与状态转换、助手任务分配、方案对比与外部任务来源 |
| [`src/hosts.rs`](../src/hosts.rs)、[`src/cli/attach.rs`](../src/cli/attach.rs) | 运行环境与远程终端 |
| [`src/remote.rs`](../src/remote.rs)、[`mobile/`](../mobile/)、[`bridge/`](../bridge/) | 远程访问 API、移动端和消息平台集成 |
| [`src/extensions.rs`](../src/extensions.rs)、[`assets/extensions/`](../assets/extensions/) | 主题、词典、插件清单和适配器 |
| [`src/collaboration.rs`](../src/collaboration.rs)、[`src/context.rs`](../src/context.rs)、[`src/notes.rs`](../src/notes.rs) | 交接摘要、事件、文件引用与行级批注 |
| [`src/cli.rs`](../src/cli.rs)、[`src/jobs.rs`](../src/jobs.rs)、[`src/recipe.rs`](../src/recipe.rs) | 命令行、IPC、运行回执与初始化配置 |
| [`src/preview.rs`](../src/preview.rs)、[`preview/`](../preview/)、[`build.rs`](../build.rs) | 独立 Swift AppKit / WebKit 助手、媒体预览及设计模式 |

## 验证

常规开发检查在仓库根目录执行。可选的 Codex 与 WebKit 测试需要分别安装 Codex 和[构建 macOS 应用](../README.zh-CN.md)。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --no-default-features
cargo test --locked --no-default-features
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

[1.0 验收记录](release.md)中，macOS arm64 共通过 115 项测试。覆盖旧库升级、十个 PTY、中文输入、窗格与副窗移交、任务依赖图与人工审批、方案采纳、自动化与待办请求、初始化配置授权、本地 Webhook、临时 Git 仓库及真实离屏 WebKit 截图。回环监听和 Unix socket 需要运行环境允许本机通信。Codex 只进行版本查询，多 Agent 任务使用本地替身。

GPUI 界面使用测试窗口，未在可见桌面逐项复核跨显示器拖动、窗口遮挡或鼠标悬停。第三方 API 使用离线样例验证，未通过真实模型、任务平台账号或远端 PR 写操作验收。Linux、Windows 和 120 Hz 性能尚未实机验证。
