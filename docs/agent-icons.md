# Agent icons

Stars bundles the [product icons](../mobile/web/agents/) for the desktop app and mobile companion. Both clients use the same files offline. Brand names and marks belong to their respective owners.

| Agent | Local file | Official source |
| --- | --- | --- |
| [Antigravity](https://antigravity.google/press/) | [agy.png](../mobile/web/agents/agy.png) | [Full-color symbol](https://antigravity.google/assets/brand/press/antigravity-symbol-full-color.png) |
| [Codex](https://openai.com/codex/) | [codex.png](../mobile/web/agents/codex.png) | [App icon](https://images.ctfassets.net/kftzwdyauwt9/YgXvGzKvVcDvpJGOFyroe/777616dd860276400c9c955688dce373/codex-app.png.png) |
| [Claude Code](https://claude.com/product/claude-code) | [claude.svg](../mobile/web/agents/claude.svg) | [Claude symbol](https://claude.com/icon.svg) |
| [Kimi Code](https://github.com/MoonshotAI/kimi-code) | [kimi.png](../mobile/web/agents/kimi.png) | [Desktop app icon](https://github.com/MoonshotAI/kimi-code/blob/08ca83131fea568d017666f6edbdaf6877c02d17/apps/desktop/build/icon.png) |
| [Grok](https://grok.com/) | [grok.svg](../mobile/web/agents/grok.svg) | [Foreground paths from the site icon](https://grok.com/images/favicon.svg) |
| [MiniMax Code](https://code.minimax.io/about) | [mcode.png](../mobile/web/agents/mcode.png) | [Product symbol](https://cdn.hailuo.ai/mavis-chat/download-preview/brand/dac3aa5b02ae/preview-agent-logo.png) |
| [ZCode](https://zcode.z.ai/) | [zcode.png](../mobile/web/agents/zcode.png) | [Site icon](https://zcode.z.ai/favicon-192x192.png?v=20260707-transparent) |
| Qoder ([global](https://qoder.com/en/cli) and [China](https://docs.qoder.cn/cli/installation)) | [qoder.png](../mobile/web/agents/qoder.png) | [Product icon](https://img.alicdn.com/imgextra/i4/O1CN01QkSxiCocd3D0prc8_!!6000000008124-2-tps-412-412.png) |
| [TRAE CLI](https://www.trae.cn/cli) | [traecli.svg](../mobile/web/agents/traecli.svg) | [Inline SVG symbol on the CLI page](https://www.trae.cn/cli) |
| [Pi](https://pi.dev/) | [pi.svg](../mobile/web/agents/pi.svg) | [Site icon](https://pi.dev/favicon.svg) |
| [Gemini CLI](https://geminicli.com/) | [gemini.png](../mobile/web/agents/gemini.png) | [CLI site icon](https://geminicli.com/icon.png) |
| [OpenCode](https://opencode.ai/brand) | [opencode.svg](../mobile/web/agents/opencode.svg) | [Square logo for dark backgrounds](https://opencode.ai/brand/files/opencode-logo-dark-square.svg) |
| [Cursor CLI](https://cursor.com/brand) | [cursor-agent.svg](../mobile/web/agents/cursor-agent.svg) | [Light app icon](https://cursor.com/marketing-static/favicon-light.svg) |
| [Qwen Code](https://qwenlm.github.io/qwen-code-docs/en/) | [qwen.png](../mobile/web/agents/qwen.png) | [Documentation icon](https://qwenlm.github.io/qwen-code-docs/favicon.png) |
| [DeepSeek Harness](https://www.deepseek.com/en/harness/) | [dsh.svg](../mobile/web/agents/dsh.svg) | [Harness site icon](https://www.deepseek.com/harness/favicon.svg) |

Antigravity, Codex, Kimi Code, Gemini CLI and Qwen Code use 96 px copies of the original PNGs. Grok and Pi use the original paths with a light foreground on dark backgrounds and a dark foreground on light backgrounds. TRAE CLI and OpenCode use a dark tile in light themes. Qwen Code uses a light tile in dark themes. DeepSeek Harness uses the original path with its default brand blue across both themes.

When changing artwork, check the [Rust registry](../src/agents/icons.rs), [mobile UI](../mobile/web/app.js) and [Android asset list](../mobile/android/src/dev/stars/companion/Main.java). Update the [offline cache](../mobile/web/sw.js) version so installed clients pick up the new files.
