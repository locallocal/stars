# Stars · v0.1.0 MVP

Stars 把本地 Shell 和多个 CLI Agent 放进同一个原生桌面窗口。可以在左栏切换会话，在中间操作终端，在右侧查看文件和 Git 变更。工作范围依据《Stars 功能设计文档》5.2 的第一阶段，布局参考《Stars UI 设计文档》第 3、4 节和 [One](https://one.stormzhang.com/)。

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

退出后重新打开，历史会话以休眠记录列出。点击记录会在原目录重新启动 CLI，使用新的用量计数。对话续接由相应 CLI 管理。单独关闭会话会移除该条索引。移除项目保留磁盘目录、Git 分支和工作树。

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
- **本地存储**使用 SQLite WAL。默认数据库为 `~/Library/Application Support/dev.Stars.Stars/stars.sqlite3`，支持通过 `STARS_DATA_DIR` 指定其他目录。只保存项目、可执行文件路径、会话信息、日志路径与聚合指标。终端滚动缓冲在内存中，Stars 不把提示词、对话正文或终端输出写进数据库。
- **预览保护**拒绝越界路径、软链接和已知敏感文件。单个文本文件和普通补丁的预览上限为 512 KiB，文件列表上限为 20,000 项。凭证脱敏覆盖常见 API 密钥、认证头、代理账密等模式，无法识别所有自定义秘密格式。请只运行可信程序。工作树隔离代码目录，进程仍使用当前用户权限。

## 从源码构建

使用稳定版 Rust、Xcode、Git 和 macOS SDK。本机验证使用 Rust 1.101.0。已有本地工具链时，可先在项目根目录执行 `source .local/env`。在其他机器上使用标准 Rust 环境即可。初次构建需下载 Cargo 依赖和 Ghostty VT 的校验版 XCFramework，后续可复用缓存。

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
| `src/telemetry.rs`、`src/store.rs` | OSC、原生日志解析、脱敏和 SQLite 元数据 |

## 验证

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
# 已安装 Codex 时，可另跑真实程序的本地版本查询
cargo test --locked local_codex_version_in_terminal -- --ignored --nocapture
```

本机通过 24 项默认测试及 1 项可选 Codex 测试。默认测试在临时目录创建仓库和 SQLite 索引，用测试程序并发运行十个真实 PTY，验证工作目录、中文输入、终端尺寸、切换和退出。端口测试会短暂监听随机的本机回环地址，检查子进程监听与无关端口的区分。可选测试仅在临时 `CODEX_HOME` 中执行 `codex --version`，通过 Ghostty VT 读取版本文本。

本次验证覆盖 macOS arm64。未进行十家账号的在线模型调用、其他平台实机验证或 120 Hz 性能基准。Chat 双视图、交棒、行级批注、多账号配额、浏览器、编排和远程接管属于功能文档后续阶段。
