<p align="center">
  <img src="assets/Stars.svg" width="112" height="112" alt="Stars 应用图标">
</p>

<h1 align="center">Stars</h1>

<p align="center"><strong>让多个编程 Agent 并行工作的原生桌面应用</strong></p>

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="#快速开始">快速开始</a> ·
  <a href="docs/workspace.md">工作台指南</a> ·
  <a href="#stars-移动端">Stars 移动端</a> ·
  <a href="#构建与测试">构建与测试</a>
</p>

在一个窗口里运行 Codex、Claude Code 和本地 Shell。给每个 Agent 分配独立的 Git 工作树，对比各自的改动，再把逐行批注发回对应的会话。

![Stars 工作台中，Codex 正在修复结算页的运费计算，右侧展示项目文件](docs/images/workspace-zh.png)

*截图中的结算项目为示例项目，Agent 用量和本机监控数据均为模拟数据。*

## 快速开始

如果已有 **`Stars.app`**，直接双击打开，跳到下方的操作步骤。

**从源码运行**需要 macOS 13 或更高版本、Git、稳定版 Rust，以及包含 Swift 编译器和 macOS SDK 的 Xcode。在仓库根目录运行以下命令，即可用 Stars 打开当前目录。

```sh
cargo run --locked -- .
```

首次构建会下载 Cargo 依赖和 Ghostty VT 框架。无需另装 Ghostty 应用，使用内置终端也无需模型账号。

在[项目 Bot](docs/bots.md) 主会话里描述需求，Bot 可以把需求拆成任务，派给同一工作区的助手。在项目的任务面板跟踪进度。同一助手一次只执行一个任务，来自不同项目的任务也会排队。

1. **添加项目。** 在顶栏选择工作区，按 **⌘O** 选择目录，配置项目 Bot 的环境、Agent 和账号。按 **⌘T** 启动 Shell。
2. **新建临时会话。** 先单独安装并登录常用的 CLI。按 **⌘N**，选择带绿点的程序。若显示「未检测到」，点「配置 → 选择程序」指定可执行文件。
3. **审阅改动。** 按 **⌘⇧J** 在同一会话的终端和对话之间切换。在右侧「变更」中选择文件。拖动鼠标选取代码，点击增删行的行号或旁边的 **+** 添加批注。按 **Esc** 返回会话。

Stars 提供[10 个 CLI 预设](docs/workspace.md#接入-cli)，Qoder 国际版与国内版共用一个入口。登录、模型请求与计费由各 CLI 自行处理。按 **⌘,** 打开[设置](docs/workspace.md#桌面设置)，在[通用 → 界面语言](docs/images/languages-zh.png)中选择简体中文、英语、法语、德语、日语或韩语，也可跟随系统。切换立即生效，移动端可独立选择语言。

## 多会话协作

| 想做什么 | macOS 操作 |
| --- | --- |
| 一边让 Agent 改代码，一边看测试输出 | 打开 Shell，按 **⌘⇧D** 向右分屏，或按 **⌘⌥⇧D** 向下分屏。 |
| [编辑文本文件](docs/workspace.md#编辑文本文件) | 在「文件」中打开文档，点铅笔图标开始编辑，按 **⌘S** 保存。「变更」保持只读。 |
| [将选区加入 Agent 上下文](docs/workspace.md#选取和复制代码) | 在「文件」「变更」或终端中选取文本，点浮动图标追加到 Agent 的对话草稿，核对后再发送。 |
| 在独立目录尝试另一种方案 | 选择「新建工作树」。Stars 从当前 `HEAD` 建立新分支，未提交的改动留在原目录。可在[设置 → 通用 → 应用数据目录](docs/workspace.md#本地数据)更改新工作树的存放位置。 |
| 请另一个 Agent 审查或接手 | 按 **⌘⇧R** 发起跨 Agent 审查，或按 **⌘⇧H** 进行会话交接。核对新会话里的草稿后再发送。 |
| 找到会话或文件 | 按 **⌘K** 打开「快速搜索」，输入名称。按 **⌘.** 在运行中的会话间轮换。 |
| 为终端留出更多空间 | 点侧栏底部按钮只保留图标。按 `⌘\` 进入[沉浸模式](docs/workspace.md#切换侧栏模式)，悬停在左缘色条上即可选择会话。 |
| 查看用量 | 按 **⌘⇧O** 打开「用量与监控」，按项目、Agent、账号或模型筛选。仅在 CLI 提供费用数据时显示金额。 |
| 监控系统资源 | 在「用量与监控」选择近 1 分钟或 5 分钟。将鼠标悬停在任一监控图上，可对比同一时刻的 CPU、内存、网络流量和系统盘读写速率。 |

<details>
<summary>查看「用量与监控」中的系统资源和 Agent 用量</summary>

![「用量与监控」中的系统资源监控、每日 Token 用量、账号配额和年度活动热力图](docs/images/observatory-zh.png)

</details>

[工作台指南](docs/workspace.md)还介绍了[开发与审阅](docs/workspace.md#开发与审阅)、[命令行与项目初始化配置](docs/workspace.md#命令行与自动化)、[完整快捷键](docs/workspace.md#常用操作)和[本地数据存储](docs/workspace.md#本地数据)。

## Stars 移动端

通过 iOS、Android 或浏览器查看会话进度、处理待审批任务，也可以在提交前逐行核对 Git 暂存区的变更。

<p align="center">
  <img src="docs/images/companion-feed.png" width="32%" alt="动态页中的部署审批与优惠券测试结果">
  <img src="docs/images/companion-sessions.png" width="32%" alt="配对主机上正在运行的 Codex 和 Claude Code 会话">
  <img src="docs/images/companion-diff.png" width="32%" alt="提交前核对运费修复的暂存区变更和提交说明">
</p>

<p align="center">
  <a href="docs/images/companion-feed.png">动态与审批</a> ·
  <a href="docs/images/companion-sessions.png">在线会话</a> ·
  <a href="docs/images/companion-diff.png">暂存区变更</a>
</p>

**在本机试用**时，进入「设置 → 移动端连接」，用右上角的开关开启远程访问，再点击「生成配对码」。在同一台电脑的浏览器打开 <http://127.0.0.1:7827/>，三分钟内输入 8 位一次性配对码。远程访问默认关闭。

**从手机连接**时，需先配置手机能访问的[私网 HTTPS 入口](docs/companion.md)。配对后的设备可以审批任务、提交暂存区改动，请只配对你信任的设备。

## 更多用法

| 指南 | 可以做什么 |
| --- | --- |
| [任务编排](docs/runs.md) · [方案对比](docs/race.md) | 把任务拆成有依赖关系的步骤，或让 2–5 款不同的 Agent 从同一提交出发，对比改动和测试结果。 |
| [外部任务](docs/integrations.md) · [助手](docs/bots.md) | 从 GitHub、Linear、Jira 工单、PR 评论或 CI 失败记录发起任务，也能让助手定期执行。 |
| [运行环境](docs/hosts.md) · [Stars 远程服务器](docs/remote.md) | 连接 SSH 主机或容器。需要在笔记本合盖后继续工作时，可在另一台常开主机运行 `stars daemon`。 |
| [移动端连接](docs/companion.md) · [消息平台集成](docs/bridge.md) | 配对设备，或通过 Slack、飞书和企业微信分配任务、处理审批。 |
| [扩展](docs/extensions.md) | 在「设置 → 扩展」搜索插件市场、查看权限。[设置 → 通用](docs/workspace.md#桌面设置)提供 16 套内置主题、9 种可关闭的背景效果和 6 种界面语言。 |

## 构建与测试

Stars [v1.0.0](Cargo.toml) 使用 Rust、GPUI、Ghostty VT 和 SQLite。macOS 预览助手使用 Swift 和 WebKit。如果想生成可双击打开的应用，先退出正在运行的开发实例，再在仓库根目录执行以下命令。

```sh
scripts/package-macos.sh --release
open dist/Stars.app
```

脚本会为当前 Mac 的架构生成 `dist/Stars.app`。本地构建使用 ad hoc 签名，未经 Apple 公证。Apple Silicon 与 Intel 双架构打包、正式签名和各平台验证进度见 [macOS 发布说明](docs/release.md)及 [Windows 与 Linux 构建指南](docs/release-windows-linux.md)。

在仓库根目录执行常规检查和测试。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

[源码索引](docs/workspace.md#源码索引) · [可选集成测试](docs/workspace.md#验证)

工作台布局参考了 [One](https://one.stormzhang.com/)。
