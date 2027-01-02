# Stars 远程服务器与移动端连接

`stars daemon` 在没有桌面窗口的情况下运行同一套 PTY、SQLite WAL、项目 Bot、工作区助手、自动化与账号服务。普通桌面与守护进程默认都不打开移动端口。向同一用户目录重复启动服务会被阻止。请把持续运行的任务放到不会随笔记本合盖而休眠的另一台机器上。SSH 断开后，进程可继续工作。宿主机断电、守护进程退出或远端 Agent 自行退出后，历史索引不等于进程快照。

## 在 Unix 上运行

macOS 包内可用 `Stars.app/Contents/MacOS/Stars daemon` 或 `Stars.app/Contents/Helpers/starsd`。也可单独构建不依赖 GPUI 的主机程序。Linux 的 Ghostty 构建条件见[平台说明](release-windows-linux.md)。

```sh
cargo build --locked --release --no-default-features --target-dir target/server
mkdir -p "$HOME/.local/bin"
install -m 755 target/server/release/stars "$HOME/.local/bin/stars"
ln -s stars "$HOME/.local/bin/starsd"  # 仅在该命令名尚未使用时执行
export PATH="$HOME/.local/bin:$PATH"
starsd --root "$PWD"
```

在同一用户的另一个终端操作。SSH 登录的非交互式 PATH 也要能找到 `stars`。服务与本地 CLI 默认使用该用户已生效的[应用数据目录](workspace.md#本地数据)。如用 `STARS_DATA_DIR` 覆盖目录，请为两者设置相同的值。机器别名可通过 `STARS_HOST_NAME` 指定。Linux 可用仓库提供的[用户服务示例](../scripts/starsd.service)，按需修改 PATH 和工作目录。无人登录时是否保持用户服务取决于系统设置。

```sh
stars status
stars attach --new codex --cwd "$PWD" --name build-main
# Ctrl+] 离开。再次执行以上命令可恢复同名在线会话。
stars attach 1
stars daemon status
stars daemon stop
```

`--name` 只在在线会话中复用，按目录与 Agent 校验。数字 ID 对应 `stars status` 列出的活动进程。`stars attach` 仅在 Unix 守护进程侧工作，通过用户私有 IPC 建立流。SSH 主机的登录认证依赖系统 OpenSSH。移动服务没有通用 shell、任意路径访问或远程键盘接口。若有存活会话，停止命令会拒绝，显式 `--confirm stop` 会结束所有会话。远程连接及容器启动见[运行环境](hosts.md)。

## 配对手机

原生应用和 PWA 安装见[Stars 移动端说明](companion.md)。在桌面端进入「设置 → 移动端连接」，用右上角的开关开启远程访问，再点击「生成配对码」。要撤销设备授权，在「已配对设备」中找到对应设备，点击「取消设备授权」并确认。也可使用以下 CLI 命令。

```sh
# 已有 Stars 实例时，使用独立终端
stars remote start
stars pair
stars devices
stars revoke 1
stars remote stop
```

默认地址为 `127.0.0.1:7827`。可用 `stars remote start 127.0.0.1:8787` 更换端口。`stars daemon --listen 127.0.0.1:7827` 会在启动时启用服务。只接受回环监听，手机连接需受信 HTTPS。单次配对码有 8 位，3 分钟内有效，连续 5 次失败即失效。成功后换取 256 位设备令牌，服务只存令牌摘要。最多 32 台设备。停止监听保留配对，取消设备授权会使相应令牌及推送订阅失效。已经交付的任务不会随之撤销。

使用 Tailscale 时，请将以下域名替换为该设备的实际 HTTPS 域名，在私有网络策略中限制访问。`STARS_PUBLIC_ORIGIN` 应传给运行服务的进程。Serve 自动处理证书并将请求转发到本机端口。[Tailscale Serve 官方说明](https://tailscale.com/docs/features/tailscale-serve)

```sh
STARS_PUBLIC_ORIGIN=https://workstation.example.ts.net starsd --listen 127.0.0.1:7827
# 在另一个终端启用本机 HTTPS 代理
tailscale serve --bg http://127.0.0.1:7827
stars pair
```

局域网也可用单独的 HTTPS 反向代理，需保留 Host、Origin、Authorization 和定长请求正文。只允许同源页面，不开启 CORS。不要记录请求正文、授权头或配对码。每个配对设备均可查看当前工作台信息并提交任务或审批，建议为多人协作创建独立低权限用户、项目和 Stars 数据目录。执行 Agent 与同一用户下的其他程序共享操作系统权限，来源标记不构成操作系统沙箱。

## 远程控制的边界

- `GET /api/state` 返回本机 Agent 状态、脱敏摘要、配额、任务助手、任务卡及历史。跨主机请在移动端原生应用中分别配对。移动端不会取回完整终端字节流。仅对运行中会话的项目目录统计受 Git 跟踪文件的增删，最多扫描 32 个不同的目录。仓库不可用或统计过大时数字可能为零。
- `POST /api/pair` 只消费配对码。`POST /api/action` 和状态读取使用 Bearer 令牌。决策按当前卡片校验目标和版本。`stars worker question "…"` 请求答复，`stars worker approval "…"` 可让任务助手请求人工审批。执行 Agent 需要等待并遵循答复。原生 CLI 自己的权限提示留在终端。手机只能发送文字任务，不会代为按下原生审批键。
- 移动端的「切换默认账号」只影响后续会话。任务助手按创建时绑定的账号执行。跨主机终端的文件抽屉仍对应桌面本地项目目录。
- 手机提交仅针对有 HEAD 的本地分支和 Git 暂存区。按树对象生成差异，拒绝特殊路径、二进制、过大的变更、合并中的仓库以及被脱敏的内容。用户确认后以受审的树和原 HEAD 创建提交，再按旧 HEAD 条件更新分支，原有未暂存改动保留。该路径使用 `git commit-tree` 与 `git update-ref`，禁用本地 hooks，无自动签名和推送。要求校验钩子或签名的仓库请在原工作台提交。

## Web Push

PWA 的即时推送可选，默认关闭。需 Node.js 22 以上、pnpm、独立 HTTPS 源和支持 Push API 的浏览器。先在服务用户下安装锁定的依赖并生成一次 VAPID 密钥。联系邮箱按实际情况修改。私钥只保存在该用户的 `~/.stars-bridge/vapid.json`，需要保护该目录及 Stars 数据库。密钥初始化不会覆盖已有文件。

```sh
pnpm --dir bridge install --frozen-lockfile --ignore-scripts
node bridge/push.mjs --init mailto:operator@example.org
export STARS_PUSH_NODE="$(command -v node)"
export STARS_PUSH_WORKER="$PWD/bridge/push.mjs"
export STARS_PUBLIC_ORIGIN=https://workstation.example.ts.net
stars daemon --listen 127.0.0.1:7827
```

只有用户在 PWA 显式启用后才登记订阅。工作台每 5 秒检查新增的待办请求和完成事件，同一轮合并为一条提示，首次同步建立基线。通知只包括通用文字和不可直接用于操作的事件编号。投递通过 Apple、Mozilla 或 Google 浏览器推送服务。过期订阅收到 404 或 410 时清理。网络、浏览器策略与系统省电可能延迟送达，应用内动态以刷新结果为准。采用 [web-push](https://github.com/web-push-libs/web-push) 处理 VAPID 与通知加密。

## 本地验收

```sh
python3 scripts/test-ga.py target/server/release/stars
node --test bridge/test.mjs
node mobile/tests/push.mjs
```

脚本使用临时目录、Git 仓库、模拟 Agent、回环端口和本地推送接收程序。它会创建并终止自己的测试实例，不接触日常工作台或真实消息通道。
