[← Back to README](../README.md) · [简体中文](workspace.md)

# Working in Stars

This guide uses macOS shortcuts. If Stars opens in Chinese, press **⌘,** and choose **通用 → 界面语言 → English**. Running sessions stay connected.

[Settings](#desktop-settings) · [Sessions](#sessions-and-worktrees) · [Agent setup](#connect-a-cli) · [Review](#chat-and-code-review) · [Automation](#use-the-stars-cli) · [Shortcuts](#macos-shortcuts) · [Data](#what-stars-reads-and-stores) · [Verification](#verification)

## Workspaces and projects

Stars starts with **My Workspace**. Click its name in the title bar to create, switch, rename or delete workspaces. Switching restores your selection and sidebar state while jobs keep running. To delete a workspace, first remove its projects, assistants and environments, then switch to another workspace.

- **Projects** own their main conversation, task board, temporary sessions, orchestration, comparisons and external issues. Choose an environment, CLI and account when adding a project. Stars creates one project Bot for the folder and all its worktrees. A folder belongs to one workspace.
- **Assistants** can work for any project in their workspace. Each has a separate role, memory, skills and MCP configuration. Describe a goal to the project Bot to request a plan. Track assignments, dependencies and results on the task board. Assign unclaimed tasks there. Each assistant has a single queue across projects. Different assistants can run concurrently.
- **Environments** belong to the workspace. Map each project to its own remote path. Temporary sessions can override the project’s environment.

Accounts, quotas, appearance, language and data location apply to the entire app. Workspace boundaries organize the interface and scheduling. Local processes retain the file access of the user running Stars.

## Sessions and worktrees

1. Press **⌘O** to open a folder. Any folder supports a shell, agents and file previews. A Git repository also shows branches, worktrees and diffs.
2. Press **⌘T** for your default shell or **⌘N** to choose a detected CLI. A green dot indicates availability. **⌘.** cycles through running sessions and leaves their processes running.
3. To let two agents edit the same repository independently, choose **New worktree** on the launch screen. Entering `feature_a` creates branch `wt/feature_a` at the current HEAD and switches to a new worktree in the [app data directory](#local-data). Uncommitted changes stay in the original checkout. The repository needs at least one commit. Names accept 1–64 ASCII letters, digits, hyphens or underscores.
4. Press **⌘D** to toggle the inspector. Select an entry in **Files** or **Diff** to preview it in the center. Diff includes staged, unstaged and untracked changes. Press **Esc** to return to the terminal or **⌘R** to refresh immediately.

While the main window is active, Stars checks the current project's branch, worktrees, files and change counts about every six seconds. Slow scans increase the interval. Returning to the window triggers an immediate check. Read-only file and diff previews follow external changes unless you're editing or have text selected.

### Agent Launcher

Press **⌥Space** or click **+** on the session bar to open **Agent Launcher**. The bottom bar shows the current account and lets you switch worktrees without losing your search or selection. To switch accounts, open **Settings → Accounts & quotas**.

- Hover over an agent or use **←** and **→** to move along the arc. Click the star or press **Enter** to start. Clicking an agent’s icon or name starts it directly.
- Type an agent name or CLI command to filter the arc. **⌘K** focuses the search field and **⌘Backspace** clears it. If nothing matches, the launch button is disabled.
- Click the page number in the upper left or press **Page Up / Page Down**. Search and arrow keys work across pages.
- Outside the search field, press **1–9** or **0** to start the corresponding agent on the first page. If Stars cannot find the CLI, it opens the program settings. Press **Esc** to go back or close the launcher.

### Edit a text file

Open a text file in **Files** and click the pencil in the preview toolbar. Press **⌘S** to save, or **Ctrl+S** on Windows and Linux. If another program has changed the file, Stars cancels the save and keeps both your draft and the version on disk. **Diff** is read-only. Open the same file in **Files** to edit the working copy.

When you switch files, Stars keeps unsaved edits in memory. Reopen the file to resume editing. Pressing **Esc** to close a file with unsaved changes prompts you to confirm. Save any changes you want to keep before quitting Stars.

### Select and copy code

**Files** and **Diff** highlight syntax for supported languages and show plain text otherwise. Drag the bottom or right scrollbar to navigate long lines and files. Hold **Shift** and turn the mouse wheel to scroll horizontally. Both sides of a split diff scroll together.

Drag to select text, double-click a word or triple-click a line. **Shift-click** to extend the selection. In **Split** view, selections stay on one side of the diff.

Press **⌘A** to select all and **⌘C** to copy. With no selection, **⌘C** copies the entire preview.

To give an agent context, choose a running agent in the current project. Select text in **Files**, **Diff** or **Terminal** and click the floating icon beside the selection. Stars appends the text to the agent’s Chat draft. Check for credentials or private data before you send it.

### Switch sidebar modes

The title bar and the bottom of the sidebar use the same icon. Choose the button based on how much of the sidebar you want to keep.

- **Title bar** — Hide the entire sidebar in immersive mode. Click again to restore the full sidebar at its saved width. The default shortcut is `⌘\` on macOS or `Ctrl+\` on Windows and Linux. Change it under **Settings → Keyboard shortcuts → Toggle immersive mode**.
- **Bottom of the sidebar** — Switch to a 56 px rail with three icons. **Projects** expands the full sidebar and reveals the project list. **Assistants** and **Environments** open their pages while keeping the rail in place.

Click the arrow beside a project to collapse or expand its file changes, worktree action and all agent sessions. Agents keep running while the project is collapsed and still count toward the total in the sidebar footer. Click the project name to open it.

The full sidebar shows **Usage & Monitoring**, **Settings** and the **sidebar switch** at the bottom, from left to right.

In immersive mode, hover over or click a colored strip at the left edge to open **Session overview**. Cyan marks running, thinking or streaming sessions. Amber flags a request for input, a failure or a suggested handoff. Green marks idle sessions and completed tasks. Only sessions with a live process appear in the list. When all processes have exited, the strips disappear.

Select a session to switch without leaving immersive mode. Move the pointer away or press **Esc** to dismiss the list. Choose **Expand sidebar** to restore the full sidebar.

### Resize the sidebar and inspector

Drag the inner edge of either panel to resize it. Double-click a divider to reset just that panel. The workspace and Settings share the sidebar width (200–400 px, default 260 px). All inspector tabs share the right panel width (260–600 px, default 340 px).

By default, Stars chooses the full sidebar or icon rail based on window width. Smaller windows can narrow the panels or float the inspector over the workspace. Widen the window to recover your preferred widths. Settings always shows its full navigation. Enable **Restore the last workspace on startup** to keep your choice of mode and panel widths across restarts.

### Split or detach a terminal

Press **⌘⇧D** to split to the right or **⌘⌥⇧D** to split below. Stars first looks for a running session outside the visible panes. If none is available, the new pane shows the launcher. You can also drag a sidebar session or top tab to a highlighted pane edge. Click a pane to move input focus and the project inspector to that session.

Press **⌘⇧W** or drag a tab outside the main window to detach a running terminal. The new window supports text input, including IME composition, scrolling and copy/paste. Select **Return to main window**, close the detached window or select the session again in the main window to bring it back. Moving a view keeps the same process alive.

### Close, hide or restart

Use the sidebar close button to end a session. Stars checks for TCP listeners in the associated process tree. Services that have detached from the tree can escape detection.

- **Keep running in background** hides the session. When closing the whole window, it minimizes the window.
- **Terminate and close** ends the affected processes. Unsaved process state is lost.

After restarting Stars, previous sessions appear as stopped. Select **Stopped · View history** to read a session with a compatible log. Restarting launches a new process in the original directory and starts a new usage counter. Each CLI handles its own conversation resumption. Closing an individual session removes its entry. [Removing a project](#local-data) leaves files, branches and worktrees on disk.

## Desktop settings

Click the gear at the bottom of the sidebar. When the icon rail is visible or immersive mode is active, the gear moves to the top right of the window. You can also press **⌘,** on macOS or **Ctrl+,** on other desktops. Search by setting or agent name with **⌘F** or **Ctrl+F**. Arrow keys and Enter select a result. Esc closes the picker or search before returning to the workspace.

![General settings in Stars with theme previews and separate interface and terminal fonts](images/settings.png)

- **General** keeps a light and dark palette for system mode. Choose from 16 built-in themes and six languages. Interface and terminal fonts have separate size controls. Changes save locally. Resetting General preserves accounts, shortcuts, extension grants and CLI paths.
- **General → [App data directory](#local-data)** lets you view, open or change the folder where Stars stores local data and new worktrees.
- **Startup and quit** can restore the last project you selected and your sidebar layout. An explicit project takes priority. Historical sessions stay dormant until you start them. Port warnings and inconclusive process checks still require confirmation.
- **Terminal and sessions** controls cursor shape, copying selections, scrolling on input and the default shell. The scrollback memory limit applies to new sessions.
- **Agents and CLI** lets you choose a detected agent for **Agent Launcher** and set a program path. Enter optional arguments as a JSON array such as `["--model","example"]`. These are plain arguments for new, manually launched local sessions only. Keep credentials out of preferences. Windows batch launchers require a standalone executable to use custom arguments.
- **Accounts & quotas**, **Notifications** and **Keyboard shortcuts** manage profiles, budgets, in-app completion and approval alerts, optional system sound and 18 remappable commands. If two commands use the same key, you can swap them.
- **[Add-ons](extensions.md)** has two searchable tabs. In **Marketplace**, import a local catalog or install and update extensions. In **Installed**, review permissions, enable, disable or uninstall extensions, and apply third-party themes and language packs. Enabled panels also appear in the workspace inspector.
- **[Mobile Access](remote.md)** lets you turn remote access on or off, generate a one-time pairing code and review paired devices. To remove a device, select **Revoke device access** and confirm.
- **Privacy and security** lets you turn off automatic CLI log reading for new sessions and review extension permissions. **About Stars** includes the version, GitHub releases and a list of dependency licenses.

Open [General → Interface language](images/languages.png) to choose 简体中文, Français, English, 日本語, 한국어 or Deutsch. Each entry shows a flag and the language’s own name. Search by name or code (such as `fr` or `de`), move with ↑ and ↓, then press Enter to switch or Esc to cancel. **System** picks the first supported language in your system preferences and falls back to English. Changes apply immediately. Sessions keep running, and terminal output, code and drafts stay as written.

In **General → Background effects**, select one preview to apply it across the workspace. Choose from Dot grid, Meteors, Twinkling stars, Rainy night, Orbits, Fireflies, Bokeh, Aurora and Electronic noise. The default is **Twinkling stars** at 25% intensity. Colors adapt to your theme, and the effects stay clear of terminal text and diffs.

**Electronic noise** covers the background with fine, evenly distributed monochrome grain. Each pixel changes brightness at random without drifting across the screen.

Drag the intensity slider from 0% to 100%. Turn on **Reduce motion** to keep the background, sidebar logo, status rings and edge strips still and switch sidebar modes instantly. Switching off **Background effects** hides only the background and preserves your selection.

Use **General → Fonts** to adjust text throughout the interface. Body text defaults to 13 px with an 18 px line height. Page titles, section headings, hints and captions start at 20, 15, 12 and 11 px. They scale with the body text. Stars uses Inter when installed and otherwise uses the system font. Code, shortcuts and live counters use a fixed-width font. The terminal has an independent font and size, defaulting to 13 px with a 20 px line height.

Desktop preferences live in `preferences.json` in the Stars data directory. Themes, language and approved extensions share `extensions.json`. The local database stores program paths, account budgets and the last project you selected. If Stars cannot read a configuration file, it leaves the file intact. Repair the file and restart Stars to load it.

## Connect a CLI

Stars runs interactive CLIs in separate pseudoterminals (PTYs) and connects to DeepSeek Harness over ACP. The CLI handles sign-in, model requests and billing. The app includes no agent executables. A shell works without a model account.

| Agent | Executable | Agent | Executable |
| --- | --- | --- | --- |
| Antigravity | `agy` | Codex | `codex` |
| Claude Code | `claude` | Kimi Code | `kimi` or `kimi-code` |
| Grok | `grok` | MiniMax Code | `mcode` |
| ZCode | `zcode` | Qoder | [Global](https://docs.qoder.com/cli/installation) `qoder` or `qodercli`<br>[China](https://docs.qoder.cn/cli/installation) `qodercn`, `qoderclicn` or `qoder-cn` |
| TRAE CLI | `traecli` | Pi | `pi` |
| [OpenCode](https://opencode.ai/docs/cli/) | `opencode` | Cursor CLI | `cursor-agent` / `agent` |
| [Qwen Code](https://github.com/QwenLM/qwen-code) | `qwen` | [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness/tree/master/packages/acp/acp) | `dsh --profile acp` |

Both Cursor CLI commands use `STARS_BIN_CURSOR_AGENT`. Stars only auto-selects an `agent` executable that it can identify as Cursor.

**DeepSeek Harness** requires the official ACP-capable `dsh`. Configure your model in Harness before launching it. Stars supplies `--profile acp` automatically. When choosing a program, select just the executable. Use an absolute path in `STARS_BIN_DSH` for a custom wrapper. Automatic detection excludes the unrelated distributed shell named `dsh`.

- Send prompts in Terminal or Chat. Use **Ctrl+C** in Terminal to cancel. Review permission requests in Terminal and type `/allow` followed by Enter to allow once. Enter alone denies the request. Chat messages and pasted text cannot grant permission.
- Direct SSH requires a trusted host and non-interactive sign-in. Docker uses `/workspace`. A custom cloud launcher handles `dsh` itself.

The single Qoder preset checks for both editions. Stars prefers the global edition and falls back to the China edition. A saved executable path or `STARS_BIN_QODER` overrides automatic selection. To restore it, choose **Reset path** and unset `STARS_BIN_QODER` if set.

The desktop and mobile clients share the same [bundled agent icons](agent-icons.md).

Open **Settings → Agents and CLI** to see local detection results and executable paths. Choose **Scan again** after installing or updating a CLI. Scanning checks files and permissions without running agents or checking sign-in status.

- **Desktop only** means Stars found a desktop app but could not resolve a usable CLI in the current environment. For Kimi Code, follow the [official CLI setup guide](https://www.kimi.com/code/docs/kimi-code-cli/guides/getting-started.html). Script-based CLIs also need their interpreter.
- For **Not found**, expand the agent and use **Choose program** to select a trusted executable. **Reset path** clears that selection.
- For **Invalid path**, choose another executable, reset the path or correct the environment variable. An invalid override stops the search to avoid launching a different installation.

Stars checks your saved path first, then an absolute path in `STARS_BIN_<ID>`, the startup `PATH` and common installation directories. Both Kimi Code commands use `STARS_BIN_KIMI`. Automatic detection covers common Node version managers, uv and agent-specific directories. On macOS, Stars also checks for `agy` inside the Gemini app bundle when launched from Finder. SSH and Docker look up commands and aliases on the target's `PATH`. Shell uses the system default.

### Accounts and budgets

Open **Settings → Accounts & quotas** to manage accounts. Choose **New separate account** to create one or click **Use** next to an existing account. Switching affects new sessions only. **New session** and **Agent Launcher** both show the current account.

The default account inherits the system environment and cannot be deleted. Each separate account and agent combination gets its own home, XDG, temporary and CLI configuration directories. Sign in through the CLI on first use. Stars does not copy existing keys. Programs still run with your OS user permissions and may share credentials through the system keychain.

Before deleting a separate account, close its running sessions, archive any bots linked to it and finish any orchestration runs that use it. Click **Delete account** and confirm. If you delete the current account, new sessions use the default account. Stars keeps the usage history, local settings and log folders. You can still view past sessions for a deleted account, but you cannot restart them.

Click **Edit budget** and fill in **5-hour limit** and **7-day limit** separately. Press **Tab** to move between the fields. Each accepts a whole number from `0` to `1000000000000`. Use `0` to disable the budget for that period. Click **Save budget**. Each agent has its own budget.

The top bar and quota cards prefer CLI-reported usage. For periods without a reported quota, an asterisk marks a local rolling estimate based on minute buckets. The countdown shows when the oldest usage leaves the window. A dash means the cost or quota is unavailable.

### Usage & Monitoring

Click the pulse icon at the bottom of the sidebar or press **⌘⇧O** to open **Usage & Monitoring**. Use **1–6** for overview, today, yesterday, seven days, 30 days and one year. **T**, **C** and **S** select tokens, cost and sessions. Press **R** to refresh or **Esc** to return.

Click the agent, project, account or model filter to open a list that scrolls independently of the charts. Use **↑** and **↓** to move, **Enter** to select and **Esc** to close the list. Select a heatmap cell or chart bar for that day's model breakdown. Quotas always reflect current usage. You can copy the **Annual usage report**.

At the bottom of the page, **System resources** shows four charts for CPU usage, memory usage, network downloads and uploads, and system disk reads and writes. Choose the last 1 or 5 minutes. Hover over any chart to see values for the same moment across all four. Stars samples about every 1.5 seconds and totals network traffic across all non-loopback interfaces. Used and total space on the system disk refresh about every 30 seconds. A dash (—) marks unavailable data. Stars keeps samples in memory only and makes no additional SSH requests. Usage dates and filters do not affect these charts.

Stars calculates usage from changes in cumulative CLI counters. Costs come from reported amounts. Success rates use recorded process exit codes. Response time uses the first token when available, otherwise the first visible reply. Time-series tracking began in the beta release. Older totals without reliable timestamps stay separate from the upgrade day's usage.

## Chat and code review

### Terminal, Chat and Prompt History

Select a running agent and press **⌘⇧J** to switch between Terminal and Chat. In a wide pane, use the split control to see both. The views share the same PTY. Click the view you want to type into. Shell sessions stay in Terminal.

Chat shows messages, expandable tool activity, diffs and approval requests. Check the live prompt in Terminal before approving an action. When structured logs are unavailable, Chat shows live terminal output.

- Press **Enter** to send or **Shift+Enter** for a new line. macOS text input supports IMEs and system dictation.
- Type `@` to find a project file or `@#` to search declarations. **Tab** picks the first result. Symbol search scans changed files first and limits how much it reads.
- Drag a file into Chat or use **+** to reference an image, PDF or source file. Stars sends a path reference. The receiving CLI decides whether to read the file.
- Open **Prompt History** to see available instructions, newest first. Restore or copy one to edit it. Drafts stay in memory per session and survive a failed terminal write. A successful write confirms delivery to the PTY only.

### Handoff, session forks and cross-agent reviews

1. From the source session, press **⌘⇧H** for a handoff or **⌘⇧R** for a cross-agent review. Select another installed CLI or a fresh instance of the same one. The new session uses the selected account. The source keeps running. If Stars cannot parse the answer, select the relevant terminal text first.
2. Check the draft before sending. It includes the workspace, changed files and task. A handoff can also include the latest answer, outstanding checks and open notes. The review prompt requests read-only work. Actual access depends on the receiving CLI and OS permissions.
3. In a review session, choose **Return review** to add the latest assistant reply or terminal selection to the parent draft. Sidebar indentation and session IDs show the relationship.

**Fork session** starts a related session from the available context or inserts `/fork` for a CLI that supports it. Related sessions share a worktree by default. Create a separate worktree first if the agents need independent files.

### Comment on a diff

Open **Diff**, select a file and choose **Unified** or **Split**. Click the line number or **+** beside an added or deleted line to attach a note. In the inspector you can jump to a note, edit it, select it, resolve it or reopen it.

Select a running agent in the same worktree, check the notes to send and use the feedback action. Review the Chat draft before sending. Tracking begins after a successful PTY write. On refresh, Stars can resolve a note when the original added or deleted line no longer appears in the diff. **Review the fix yourself** before accepting it.

### Browser and Design Mode

In **Browser**, enter a loopback address such as `localhost:5173` or select a project HTML, Markdown, image, PDF, audio or video file. The macOS preview helper starts on demand, follows the workspace window and supports reload, back and forward. Web previews allow same-origin loopback resources. External CDN assets may be missing.

In the preview, choose the element picker, hover to locate a component, click and inspect the crop. Add it to the draft to bring the selector, structure, computed styles and temporary PNG path back to the current worktree. If no agent is active, start one and add the selection from **Browser**. Check screenshots and page text for private data before sending. Stars clears temporary screenshots when the desktop instance exits.

## Use the Stars CLI

The desktop app and CLI share an executable. Start the app, then open another terminal. From the source root, choose the path that matches how you started Stars. If you installed the app in Applications, use `/Applications/Stars.app/Contents/MacOS` as the directory instead.

```sh
# When running with cargo run
export PATH="$PWD/target/debug:$PATH"

# For the packaged app, use this line instead
# export PATH="$PWD/dist/Stars.app/Contents/MacOS:$PATH"
stars --version
stars --help
stars status
stars run status
stars bot list
stars schedule list
```

On case-sensitive filesystems, invoke the executable as `Stars` or create a lowercase `stars` symlink on your `PATH`. The following examples run from the target repository. **The first command creates a worktree and sends a real task to Codex using your signed-in account.** The second requires a local server and returns a temporary PNG path.

```sh
stars worktree create --name docs-review --agent codex --prompt 'Review the documented flags against the CLI. Do not edit files.'
stars preview open http://localhost:3000 --screenshot
```

One desktop instance or daemon owns the scheduler for each data directory. Local IPC uses private sockets on Unix and named pipes on Windows. Agent sessions with local event support receive `STARS_CLI`, `STARS_SESSION_ID`, `STARS_EVENT_SOCKET` and `STARS_CONTROL_SOCKET`. An assigned agent can report progress, request a decision or mark work complete from inside its assigned session.

```sh
stars worker heartbeat '45% complete. Checked the API.'
stars worker question 'Should I include the migration?'
stars worker done 'Verified the flags against the CLI.'
```

The agent CLI must allow these commands. Completing a task can start dependent work. Handle first-time login, repository trust and permission prompts yourself. Taking over the terminal before the initial automated input cancels that input. A terminal write alone cannot establish that the model accepted the task.

Scheduling runs while the desktop app or daemon is active. Check unfinished orchestration runs before resuming after a restart. Manual approvals determine when tasks can start. Processes already running keep the permissions of the local account. Only automate trusted repositories and reviewed tasks. See [Mobile Access](remote.md) for mobile approvals.

### Add skills and MCP servers to one bot

Open **Bots → My bots** and click **Skills & MCP** on the bot’s card. Choose **Add in chat**, enter your request and confirm the task. If a task is already running, choose **Open session**. For example, ask the bot to do either of the following.

- **Save a workflow** — “Create a skill called `release-check` for this bot. Before each release, check the version, test results and changelog. Report blockers and wait for my approval before publishing.”
- **Connect a tool** — “Add a local MCP server named `builds` for this bot only. Start it with `build-mcp --read-only` and list its tools without triggering a build.”

Use **Refresh** to check the names after installation. The folder icons open the bot’s skills and MCP configuration directories. **All sessions of this bot share these installations.** Other bots and ordinary project sessions do not inherit them, even if they use the same project, agent and account.

Stars rebuilds the skill index for each task. The agent can read the relevant `SKILL.md` on demand. Agents that support native discovery can load the configuration in a new session. Support varies by agent and version. Refreshing the list leaves the running agent unchanged.

In the current session, the agent can use the following commands directly. Stars checks which bot owns the session. These commands are unavailable in ordinary project sessions and standalone terminals. Replace the sample program and URL with trusted ones. Check the tool list for the actual name and JSON arguments before calling a tool.

| Action | Command inside the bot session |
| --- | --- |
| List installed skills | `"$STARS_CLI" bot skill list` |
| Install a single skill file from standard input | `"$STARS_CLI" bot skill install release-check < ./SKILL.md` |
| List configured MCP servers | `"$STARS_CLI" bot mcp list` |
| Add a local server | `"$STARS_CLI" bot mcp add builds -- build-mcp --read-only` |
| Add a remote server | `"$STARS_CLI" bot mcp add docs --url https://docs.example.com/mcp` |
| Discover tools on a server | `"$STARS_CLI" bot mcp tools builds` |
| Call a tool with a JSON object on standard input | `"$STARS_CLI" bot mcp call builds latest_build < ./arguments.json` |
| Remove a server configuration | `"$STARS_CLI" bot mcp remove builds` |

Existing names are never overwritten. Single-file installs accept nonempty UTF-8 text up to 64 KiB. For a multi-file skill, place the manifest at `<bot home>/skills/<name>/SKILL.md` and keep its resources in the same skill directory. Skill names accept 1–64 letters, digits, hyphens or underscores.

The built-in MCP client lists and calls tools over local stdio or Streamable HTTP with JSON or SSE responses. Use HTTPS for remote servers. Loopback addresses also accept HTTP. The client does not handle OAuth sign-in or legacy SSE endpoints. Calls have a 30-second timeout, a 128 KiB request limit and a 1 MiB response limit.

**Check permissions before connecting.** Each bot uses a separate `HOME`, so the agent may ask you to sign in again. Processes retain the permissions of your OS account. Even listing tools starts the configured local program. Remote calls send your arguments to the server. Keep credentials out of chat, skill files and command lines.

### Initialize worktrees with stars.yaml

Place `stars.yaml` at the original repository root. Every field is optional. This example shares credentials and dependencies with the new worktree. Remove any entries you do not need. Shared files expose their contents to both worktrees, and concurrent dependency changes can interfere with each other.

```yaml
symlinks:
  - .env
  - node_modules
port: true
setup:
  - [npm, run, prepare]
```

From an independent terminal in the original repository, run `stars recipe show`. Review the file, the scripts it calls and the displayed fingerprint. Authorize with `stars recipe trust <full-SHA-256>`, replacing the placeholder with the full digest. Use `stars recipe revoke` to withdraw trust.

Trust is tied to the original repository's resolved path and the contents of `stars.yaml`. Stars skips initialization for new or changed settings until you approve them. Review code invoked by setup scripts separately. The same settings apply to ordinary worktrees and those created from **Orchestration**, **Compare Agents** and **Issues & Reviews**.

| Field | Behavior |
| --- | --- |
| `symlinks` | Accepts top-level regular files and directories only. Nested paths, existing symlinks and `.git` are rejected. A destination collision preserves the existing file and reports an error. |
| `port` | Chooses a distinct local port for each new worktree in this app run. Setup commands and sessions receive `PORT`. Another program can claim the port before your server binds it. |
| `setup` | Runs argument arrays in order without implicit shell expansion. Each command has a 120-second timeout. If setup fails, the new worktree remains available for inspection. |

## macOS shortcuts

These shortcuts apply in the main workspace. Dialogs, detached windows and **Usage & Monitoring** handle some keys locally.

| Keys | Action |
| --- | --- |
| **⌘,** / **⌘F** | Open Settings or search within Settings |
| **⌘O** / **⌘N** / **⌘T** | Open a folder, choose an agent or start a shell |
| **⌘.** | Cycle through running sessions |
| **⌥Space** | Open [Agent Launcher](#agent-launcher). Type to search or press a number to launch a preset |
| **⌘K** | Open **Quick Search** to find environments, projects, sessions, bots, loaded issues, commands and files. Tab changes categories, arrows select and Enter opens. Prefix a query with `@` for bots only |
| **⌘M** / **Esc** | Open **Orchestration** or return from an active tool page |
| **⌘⇧O** | Open **Usage & Monitoring** |
| **⌘⇧J** / **⌘⇧H** / **⌘⇧R** | Toggle Terminal and Chat, hand off or request a review |
| **⌘⇧D** / **⌘⌥⇧D** | Split right or below |
| **⌘⇧W** | Detach the current running terminal |
| `⌘\` / **⌘D** | [Toggle immersive mode](#switch-sidebar-modes) or toggle the inspector |
| **⌘R** | Refresh files, changes and the current preview |
| **⌘S** / **⌘Z** / **⌘⇧Z** | Save, undo or redo in the file editor |
| **⌘A** | Select all text in the preview or on the active side of a split diff |
| **⌘C** / **⌘V** | Copy a selection or preview, or paste into the focused editor or terminal. Risky terminal pastes require confirmation |
| **Ctrl+C** | In Terminal, copy and clear a selection. Otherwise pass Ctrl+C to the program |
| **Shift+Page Up** / **Shift+Page Down** | Scroll through terminal history |
| **⌘W** | Return a detached terminal to the main window. In a split, close the focused pane. In a single pane, close the preview first or close the session |
| **⌘Q** | Request app exit, including checks for running sessions |

**⌘K** searches the current project's already loaded GitHub, Linear, Jira, PR review and CI entries. Type a nonempty query in All or Projects to include files. For terminal programs that capture mouse input, hold **Shift** while dragging to select text. If shell icons are missing, install a compatible Nerd Font such as Hack Nerd Font Mono.

Press **⌘K** in the workspace to open **Quick Search**. Search for **Add-ons**, **Marketplace** or the name of an enabled extension tool. Each run requires confirmation. Results appear in **Settings → Add-ons**.

## What Stars reads and stores

### Terminal signals (L1)

Stars interprets OSC `133`, `633` and `9;4` when a program emits them. The top bar uses fixed-width numbers and includes system CPU and memory usage.

### Local logs (L2)

Stars reads Codex, Claude Code, Kimi Code and Pi session logs incrementally. DeepSeek Harness streams messages and tool status over ACP during a session. Other presets use terminal signals by default. To point Stars at compatible JSONL files, set an absolute directory in `STARS_<ID>_LOG_DIR`, for example `STARS_CODEX_LOG_DIR`. Records need matching workspace and session identifiers and supported usage fields. Concurrent instances of the same CLI in one directory can make attribution ambiguous. Separate worktrees help.

### Optional local events

An adapter can send up to 32 KiB of UTF-8 JSON to the session's `STARS_EVENT_SOCKET` over a Unix datagram or Windows named pipe. Stars leaves third-party hook configuration alone.

```json
{"type":"tool_result","title":"Test","text":"Passed","elapsed_ms":820}
```

Event types include `tool`, `tool_start`, `tool_result`, `approval`, `diff` and `status`. The task engine also handles `worker_done`, `heartbeat`, `question` and `waiting_user`.

### Local data

View or open the current folder in **Settings → General → App data directory**. On macOS the default is `~/Library/Application Support/dev.Stars.Stars/`.

1. To change the location, choose an empty, writable folder outside your Git repositories that only you can access and confirm your choice. You can cancel the change here before restarting.
2. Save your work, quit Stars completely and reopen the desktop app. Stars copies its database, preferences, extension settings, account profiles, bot data, project setup approvals and sandbox data before switching to the new folder. Stars keeps the original folder and won't overwrite existing data at the destination.

New worktrees go under `<data>/worktrees/<repo>-<short-path-hash>/<worktree-name>`. This also applies to worktrees created through the CLI, **Issues & Reviews**, **Orchestration** and **Compare Agents**. The path hash distinguishes repositories with the same name. **Existing worktrees stay in place. Keep their directories intact while you use them.**

Keep `workspace-location.json` in the default directory. It records the active directory and any pending change. The CLI and daemon use the active directory for the current user. Setting `STARS_DATA_DIR` before launch overrides the location for that process and leaves the saved choice intact. Programs connecting to the same instance need to use the same data directory.

Stars uses a fresh `workspaces.sqlite3` database in SQLite WAL mode. This release starts with an empty workspace and leaves earlier databases untouched.

- The database stores projects, environment bindings, pairing-token digests, optional push subscriptions, executable paths, account aliases, session relationships, log paths, preview URLs, notes and aggregate metrics.
- Stars keeps terminal scrollback in memory and omits ordinary conversation bodies and terminal output from the database. Agent CLIs may keep their own logs.
- Recovery data includes orchestration goals, tasks, human instructions, up to 96 recent redacted reports, agent comparison metadata and test results, bot schedules, task prompts, dependencies, queue state and summaries. Each bot keeps its `SOUL.md`, `MEMORY.md`, skills and MCP configuration under `<data>/workspaces/<workspace-id>/bots/bot-<id>/`. Project Bots use `projects/<project-id>/bot-<id>/` under the same workspace directory.
- **Pause related schedules before removing a project.** Removing the project clears local session, note and usage indexes. The project Bot, tasks and project schedules are also removed. Source files, Git worktrees, branches and CLI logs remain on disk.

The file index lists up to 20,000 items. **Files** can preview and edit UTF-8 text up to 512 KiB. In **Diff**, the working file and the patch can each be up to 2 MiB.

Preview checks reject paths outside the project, symlinks and known sensitive files. Stars blocks edits to read-only files and redacted text. Redaction covers common API keys, authorization headers and proxy credentials. Custom secrets can still appear. Worktrees isolate edits, and account profiles separate configuration. Neither restricts a program running with your OS permissions.

## Source map

The desktop and daemon share one engine. GPUI sends a `Command` for each operation that needs the engine. The engine processes commands in order and sends back an `Update`. The main window owns the foreground task that applies those updates and forwards frames to detached windows by session ID. Closing a detached window returns its session to the workspace and leaves the PTY running.

For a new workspace action, start in `ui/actions.rs` and the relevant feature view. Define any engine messages in `engine/protocol.rs`, route them in `engine/router.rs` and apply results in `ui/events.rs`. Shared data types are independent of GPUI and SQLite. The scheduler and storage tests also run with the desktop feature disabled.

| Source | Responsibility |
| --- | --- |
| [main.rs](../src/main.rs), [ui/application.rs](../src/ui/application.rs), [ui/lifecycle.rs](../src/ui/lifecycle.rs) | CLI dispatch, GPUI startup and window lifetime |
| [agents.rs](../src/agents.rs), [session.rs](../src/session.rs), [ledger.rs](../src/ledger.rs), [redaction.rs](../src/redaction.rs) | Agent presets, launch paths, session and usage types, shared redaction rules |
| [ui/mod.rs](../src/ui/mod.rs), [ui/actions.rs](../src/ui/actions.rs), [ui/events.rs](../src/ui/events.rs), [ui/sessions.rs](../src/ui/sessions.rs) | Workspace state, user actions, engine updates and session selection |
| [ui/components.rs](../src/ui/components.rs), [ui/layout/](../src/ui/layout/), [ui/panes/](../src/ui/panes/), [ui/input/terminal.rs](../src/ui/input/terminal.rs) | Shared controls, responsive columns, tiled and detached windows, terminal rendering |
| [ui/dialog.rs](../src/ui/dialog.rs), [ui/chat.rs](../src/ui/chat.rs), [ui/inspector.rs](../src/ui/inspector.rs) | Dialog state, chat drafts, project files and diffs |
| [engine.rs](../src/engine.rs), [engine/protocol.rs](../src/engine/protocol.rs), [engine/router.rs](../src/engine/router.rs), [engine/reactor.rs](../src/engine/reactor.rs) | Engine ownership, commands and updates, routing and timed work |
| [engine/lifecycle.rs](../src/engine/lifecycle.rs), [engine/terminal.rs](../src/engine/terminal.rs), [engine/delivery.rs](../src/engine/delivery.rs) | Process generations, frame subscriptions, prompt delivery and receipts |
| [pty.rs](../src/pty.rs), [pty/process.rs](../src/pty/process.rs), [vt.rs](../src/vt.rs) | PTY I/O, process trees, listening ports and Ghostty VT state |
| [projects.rs](../src/projects.rs), [projects/edit.rs](../src/projects/edit.rs), [engine/project.rs](../src/engine/project.rs) | File indexing, editing and saving, worktrees, diffs and background scans |
| [telemetry.rs](../src/telemetry.rs), [telemetry/](../src/telemetry/), [transcript.rs](../src/transcript.rs) | Terminal signals, log discovery, incremental reads, usage and Chat messages |
| [store.rs](../src/store.rs), [store/schema.sql](../src/store/schema.sql), [store/sessions.rs](../src/store/sessions.rs), [store/profiles.rs](../src/store/profiles.rs), [store/usage.rs](../src/store/usage.rs) | SQLite schema, session links, accounts, quotas and minute buckets |
| [runs/scheduler.rs](../src/runs/scheduler.rs), [runs/state.rs](../src/runs/state.rs), [bots/dispatch.rs](../src/bots/dispatch.rs), [race/](../src/race/), [integrations.rs](../src/integrations.rs) | Task orchestration and scheduling, bot assignments, agent comparisons and issue providers |
| [collaboration.rs](../src/collaboration.rs), [context.rs](../src/context.rs), [notes.rs](../src/notes.rs) | Handoffs, local events, file references and line notes |
| [cli.rs](../src/cli.rs), [jobs.rs](../src/jobs.rs), [recipe.rs](../src/recipe.rs) | CLI, local IPC, job events and worktree initialization |
| [hosts.rs](../src/hosts.rs), [attach.rs](../src/cli/attach.rs) | Environment management and remote terminals |
| [remote.rs](../src/remote.rs), [mobile](../mobile/), [bridge](../bridge/) | Remote API, mobile clients and messaging integrations |
| [extensions.rs](../src/extensions.rs), [extension assets](../assets/extensions/) | Themes, translations, manifests and adapters |
| [preview.rs](../src/preview.rs), [preview](../preview/), [build.rs](../build.rs) | Swift AppKit and WebKit helper, media previews and Design Mode |

## Verification

Run these checks from the source root. Some tests require loopback networking and Unix sockets.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --no-default-features
cargo test --locked --no-default-features
```

For optional macOS checks, install Codex and [build the app](../README.md) first. The local app bundle uses an ad hoc signature. Developer ID signing and notarization are separate [release steps](release.md). GPUI compiles Metal shaders at runtime. You do not need to install the Ghostty application.

```sh
# Query the installed Codex version through a real PTY.
cargo test --locked local_codex_version_in_terminal -- --ignored --nocapture

# Load a page and capture a screenshot in offscreen WebKit.
dist/Stars.app/Contents/Helpers/StarsPreview --self-test --offscreen

# Include the optional checks using the packaged binaries and cached dependencies.
STARS_TEST_CLI="$PWD/dist/Stars.app/Contents/MacOS/Stars" \
STARS_TEST_PREVIEW="$PWD/dist/Stars.app/Contents/Helpers/StarsPreview" \
cargo test --locked --offline -- --include-ignored
```

The [1.0 release record](release.md) reports 115 passing tests on Apple Silicon, including database upgrades, ten PTYs, Chinese input, pane and window transfers, task dependencies and approvals, adopting a proposed solution, schedules, inboxes, worktree setup authorization, local webhooks, temporary Git repositories and offscreen WebKit screenshots.

The live Codex check queries its version. Multi-agent tests use local stand-ins, and provider tests use offline fixtures. These checks do not cover live model accounts, third-party issue trackers or remote PR writes. GPUI test windows leave cross-display dragging, occlusion and hover behavior to manual verification. Intel hardware, native Linux and Windows builds, and sustained 120 Hz rendering also need separate validation.
