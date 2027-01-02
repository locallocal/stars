<p align="center">
  <img src="assets/Stars.svg" width="112" height="112" alt="Stars app icon">
</p>

<h1 align="center">Stars</h1>

<p align="center"><strong>A native desktop workspace for running coding agents side by side.</strong></p>

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="docs/workspace.en.md">Workspace guide</a> ·
  <a href="#stars-mobile">Stars Mobile</a> ·
  <a href="#build-and-test">Build and test</a>
</p>

Run Codex, Claude Code and your shell in one window. Ask the project Bot to split up the work, track assignments on the task board and send review comments back to the agent that wrote the code.

![Stars showing a Codex conversation, a shipping calculation fix and the checkout project’s files](docs/images/workspace.png)

*The screenshots use a sample checkout project with simulated agent usage and system metrics.*

## Quick start

If you already have **`Stars.app`**, open it and skip to the numbered steps.

To **run from source on macOS 13 or later**, install Git, stable Rust and Xcode with Swift and the macOS SDK. Run this from the repository root to open the current directory in Stars.

```sh
cargo run --locked -- .
```

The first build downloads Cargo dependencies and the Ghostty VT framework. You can use the built-in terminal without installing Ghostty or signing in to a model provider.

**Switch languages** in [Settings → General → Interface language](docs/images/languages.png). Choose Simplified Chinese, English, French, German, Japanese or Korean, or follow the system. If Stars opens in Chinese, press **⌘,** on macOS and select **通用 → 界面语言 → English**. Stars Mobile saves its own language on each device.

Click a project to open its settings, task board and [project Bot](docs/workspace.en.md#workspaces-and-projects) conversation in one view. It can break a request into tasks and assign them to assistants in the workspace. Drag cards to assign work or reorder an assistant’s queue. Each assistant runs one task at a time, including when other projects share it.

1. **Add a project.** Choose a workspace in the title bar. Press **⌘O** to select a folder and configure the project Bot’s environment, CLI and account. Use **⌘T** to start a shell.
2. **Start a session.** Install and sign in to your preferred CLI. Choose **New session** from the project’s **…** menu or press **⌘N** to open the Agent Launcher. Choose **Local** under **Environments** to check agents, configure program paths or open a terminal.
3. **Inspect the result.** Press **⌘⇧J** to switch between Terminal and Chat in the same agent session. Open **Diff** on the right and select a file. Drag across code to select it, or click the line number or **+** beside a change to leave a comment. **Esc** returns to the session.

Stars has [10 CLI presets](docs/workspace.en.md#connect-a-cli). Both Qoder editions share one preset. Each CLI handles its own authentication, model requests and billing.

## Work across sessions

| Task | How to do it on macOS |
| --- | --- |
| Keep tests visible while an agent works | Open a shell, then press **⌘⇧D** to split right or **⌘⌥⇧D** to split below. |
| [Edit a text file](docs/workspace.en.md#edit-a-text-file) | Open a file in **Files**, click the pencil and press **⌘S** to save. **Diff** stays read-only. |
| [Add context to a chat](docs/workspace.en.md#select-and-copy-code) | Select text in **Files**, **Diff** or **Terminal** and click the floating icon. Review the agent’s draft before sending. |
| Keep parallel edits separate | Tell the coding assistant to create its own Git worktree and report the branch and path. Other assistants can stay in the project directory. Stars leaves this decision to each assistant. |
| Ask for a second opinion | Press **⌘⇧R** for a cross-agent review or **⌘⇧H** for a handoff. Check the new session’s draft before sending. |
| Find a session or file | Press **⌘K** to open **Quick Search** and type a name. Press **⌘.** to cycle through live sessions. |
| Give the terminal more room | Use the bottom sidebar button to keep only icons. Press `⌘\` for [immersive mode](docs/workspace.en.md#switch-sidebar-modes) and hover over a colored strip to switch sessions. |
| Check usage | Press **⌘⇧O** to open **Usage & Monitoring**. Filter by project, agent, account or model. Costs appear when the CLI reports them. |
| Monitor local resources | In **Usage & Monitoring**, select the last 1 or 5 minutes. Hover over a chart to compare CPU, memory, network traffic and system disk activity at the same moment. |

<details>
<summary>View live resource charts and agent usage in Usage &amp; Monitoring</summary>

![Usage & Monitoring showing local resource charts, daily token usage, account quotas and a yearly activity heatmap](docs/images/observatory.png)

</details>

The [workspace guide](docs/workspace.en.md) covers [code review](docs/workspace.en.md#chat-and-code-review), [CLI commands](docs/workspace.en.md#use-the-stars-cli), [keyboard shortcuts](docs/workspace.en.md#macos-shortcuts) and [local data storage](docs/workspace.en.md#local-data).

## Stars Mobile

Follow running sessions, respond to approval requests and review staged changes before committing from iOS, Android or the web.

<p align="center">
  <img src="docs/images/companion-feed.png" width="32%" alt="Feed with a pending deployment decision and completed coupon tests">
  <img src="docs/images/companion-sessions.png" width="32%" alt="Active Codex and Claude Code sessions on the paired host">
  <img src="docs/images/companion-diff.png" width="32%" alt="Staged shipping fix and editable Git commit message">
</p>

<p align="center">
  <a href="docs/images/companion-feed.png">Approval feed</a> ·
  <a href="docs/images/companion-sessions.png">Live sessions</a> ·
  <a href="docs/images/companion-diff.png">Staged diff</a>
</p>

To try the web app **on the same computer**, open **Settings → Mobile Access** in Stars. Use the switch at the top right to enable remote access, then select **Generate code**. Open <http://127.0.0.1:7827/> and enter the eight-digit code within three minutes. Remote access is off by default.

For a phone, set up a [private HTTPS endpoint](docs/companion.md) reachable from the device. Pair only trusted devices. A paired device can approve tasks and commit staged changes.

## More workflows

These feature guides are in Simplified Chinese.

| Guide | What you can do |
| --- | --- |
| [Project Bot and assistants](docs/bots.md) | [Create assistants](docs/workspace.en.md#manage-assistants), customize avatars and roles, assign tasks and review results on the task board. |
| [Assistant automation](docs/bots.md#自动化) | Schedule recurring tasks from the CLI or trigger an assistant with a local webhook. |
| [Environments](docs/hosts.md) · [Remote Stars Server](docs/remote.md) | Connect an SSH host or container. Run `stars daemon` on an always-on machine for work that needs to continue while your laptop sleeps. |
| [Mobile Access](docs/companion.md) · [Messaging integrations](docs/bridge.md) | Pair devices or route tasks and approvals through Slack, Feishu or WeCom. |
| [Add-ons](docs/extensions.md) | Search the marketplace and review permissions in **Settings → Add-ons**. Choose from 16 built-in themes, nine optional background effects and six interface languages in [Settings → General](docs/workspace.en.md#desktop-settings). |

## Build and test

Stars [v1.0.0](Cargo.toml) uses Rust, GPUI, Ghostty VT and SQLite. The macOS preview helper uses Swift and WebKit. To build an app bundle for your Mac, quit any running development instance and run the following from the repository root.

```sh
scripts/package-macos.sh --release
open dist/Stars.app
```

The script creates `dist/Stars.app` for the current architecture with an ad hoc signature. The local build is unnotarized. See the guides in Chinese for [universal Apple Silicon and Intel builds](docs/release.md) and [Windows and Linux builds](docs/release-windows-linux.md).

Run the standard checks from the repository root.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

[Source map](docs/workspace.en.md#source-map) · [Optional integration tests](docs/workspace.en.md#verification)

The workspace layout was inspired by [One](https://one.stormzhang.com/).
