# 1.0.0 构建和验收

版本来自 `Cargo.toml`。签名需要发布方的真实身份，构建机上仅使用已配置的密钥和证书。私钥、口令、开发密钥库和调试数据均不进入源码包。`dist` 存放本地输出。仓库提供[手动跨平台验证工作流](../.github/workflows/verify-ga.yml)，不会在普通提交后自动触发，也不上传正式版本。

## macOS 13 及以上

构建机准备 Rust、Xcode、Git 和两个目标的 Rust 标准库。首次构建需要 Ghostty 依赖，弱网环境可将已验证的 XCFramework 目录提供给 `GHOSTTY_RELEASE_DIR`。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/release-macos.sh --universal
```

本地模式生成 `dist/Stars.app`、`dist/Stars-v1.0.0-macos-universal-local.zip` 及 SHA-256。省略 `--universal` 时仅构建当前架构。主程序和 WebKit 助手分别核验架构。脚本解压并验证嵌套签名与 CLI 版本。该模式使用本机 ad hoc 签名，不能代表 Apple 已验证来源。

### 正式发布

使用预先配置的 Developer ID Application 身份、已保存在钥匙串的 notarytool 配置名称。正式脚本会将提交包发送给 Apple 的公证服务，仅在发布方确认提交时运行。签名要求与公证流程见 [Apple 官方指南](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)。

```sh
export STARS_DEVELOPER_ID='Developer ID Application: Organization (TEAMID)'
export STARS_NOTARY_PROFILE='stars-notary'
scripts/release-macos.sh --universal --official
```

脚本先签助手，再签应用，启用 Hardened Runtime 与时间戳。公证接受后附加票据，执行 stapler、Gatekeeper 和解压后的签名校验。仅校验成功时生成不带 `-local` 的 ZIP。独立的 `dist/Stars.app` 是本机构建副本，分发使用正式 ZIP。

## Windows、Linux 与手机

- [Windows 与 Linux](release-windows-linux.md) 分别说明 MSVC、ConPTY、Inno Setup、Authenticode、GNU/Linux 的 X11 与 Wayland、归档、Debian 包与独立验签。
- [Stars 移动端构建与安装](companion.md) 包含 iOS 工程、Android 构建、PWA 和模拟器验证方式。本地 APK 为开发签名，iOS 模拟器包不能安装到真机。商店发行另需签名与发布账号。
- [无头运行](remote.md) 可分开构建，无需安装 GPUI。移动 API 与 PWA 资源编入二进制。

## 本机验证记录

| 范围 | 已验证 | 仍需外部环境验证 |
| --- | --- | --- |
| macOS | Apple Silicon 启动、115 项 Rust 测试、Clippy、真实离屏 WebKit、双架构编译与本地验签 | Intel 硬件运行、正式签名公证、120 Hz 持续性能 |
| 运行时 | 隔离 PTY 和 starsd 重连、权限校验、模拟云启动器、工作树绑定 | 真实 SSH、Docker 引擎和付费云环境 |
| 移动端连接 | 临时仓库配对、拒绝重放、审批、局部暂存保护、撤销、Web Push 本地接收、桥接离线测试 | 私网 HTTPS、厂商投递、真实机器人及用户账号 |
| 手机 | iOS、Android 模拟器安装冷启动，Chrome 交互与模拟推送 | 真机语音、节电和后台投递 |
| Windows、Linux | Windows IPC 模块目标架构类型检查，Linux 临时签名和篡改校验，打包脚本与工作流 | 目标系统原生构建安装、显示后端、发行证书和签名包 |

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/test-ga.py dist/Stars.app/Contents/MacOS/Stars
pnpm --dir bridge install --frozen-lockfile --ignore-scripts
node --test bridge/test.mjs
node mobile/tests/ui.mjs
node mobile/tests/push.mjs
```

部分测试需要可用本机回环端口、Unix 套接字、WebKit、Chrome 或平台模拟器。测试中的模型、消息与推送操作使用本地替身，已安装的 Codex 仅作版本查询。
