# 消息平台集成

每个桥接进程只连接一台 Stars、一个 IM 会话和一组明确的成员。需要 Node.js 22 以上和 pnpm。建议在服务主机上用单独的受限系统用户运行。不要把厂商令牌和桥接凭据放进项目目录、启动参数或 Agent 配置。

## 选一个通道

| 通道 | 运行参数 | 进程环境 | 白名单标识 |
| --- | --- | --- | --- |
| Slack | `slack` | `STARS_SLACK_APP_TOKEN`、`STARS_SLACK_BOT_TOKEN` | Channel ID 和 User ID |
| 飞书 | `feishu` | `STARS_FEISHU_APP_ID`、`STARS_FEISHU_APP_SECRET` | chat_id 和成员 open_id |
| 微信的企业微信机器人 | `wecom` | `STARS_WECOM_BOT_ID`、`STARS_WECOM_SECRET` | 群聊 chatid 或私聊 userid，以及成员 userid |

- Slack 应用开启 Socket Mode 和交互。为应用级令牌配置 `connections:write`，机器人配置 `chat:write`、`app_mentions:read`，订阅 `app_mention`。私信另需 `message.im` 和 `im:history`。群内 @应用，发送下方命令。分配任务后的进度回到原线程，审批卡附批准与驳回按钮。参考 [Slack Bolt Socket Mode](https://docs.slack.dev/tools/bolt-js/concepts/socket-mode/)。
- 飞书自建应用启用机器人和长连接，在应用权限内订阅 `im.message.receive_v1` 并授权收发目标会话消息。使用 SDK 的长连接和事件分发，状态用交互卡显示，回复按消息 ID 关联。参考 [飞书 Node SDK](https://github.com/larksuite/node-sdk)。
- 企业微信使用支持长连接模式的智能机器人，接收文本并发送 Markdown 进度消息。群内按企业设置 @应用。此通道接入企业微信，未实现个人微信账号托管。参考 [企业微信官方 Node SDK](https://github.com/WecomTeam/aibot-node-sdk)。

## 绑定及运行

在服务主机的 Stars 桌面端打开[设置 → 移动端连接](remote.md)，开启远程访问。以下示例通过管道传入一次性配对码。请改用目标会话和成员的真实 ID，多个成员以逗号隔开。不要在测试中绑定真实群聊。默认端口为 7827，改用其他端口时相应设置 `STARS_BRIDGE_PORT`。

```sh
pnpm --dir bridge install --frozen-lockfile --ignore-scripts
export STARS_BRIDGE_CHANNEL=C_EXAMPLE
export STARS_BRIDGE_USERS=U_EXAMPLE
stars pair | node bridge/main.mjs slack --pair
# 通过服务管理器或密钥管理器给桥接进程提供上表所需的厂商凭据
node bridge/main.mjs slack
```

进程不对公网开放回调端口。配对信息和去重记录存于 `~/.stars-bridge`，只有本机文件访问保护。每个通道配对一次即可。重绑后请执行 `stars devices` 和 `stars revoke ID` 清理旧凭据。启动表示同意将这台工作台的任务标题、有限摘要、增删统计和事件编号发送到绑定的会话。群里所有成员都可能看到进度，发起操作还需在成员白名单中。请为不同团队隔离数据目录和权限。

## 可用消息

| 消息 | 作用 |
| --- | --- |
| `bots` 或 `任务助手` | 查看可用的任务助手 |
| `@dev 修复单测并汇报` | 只有一个可用项目时直接分配任务。有多个可用项目时返回项目编号列表 |
| `@dev --project 10 修复单测并汇报` | 指定项目编号。项目 Bot 只能在所属项目中执行 |
| `feed` | 查看最近的动态与请求编号 |
| `approve 卡片编号` | 批准助手发来的审批请求 |
| `reject 卡片编号 原因` | 驳回 |
| `reply 卡片编号 内容` | 回复助手的问题 |

支持「批准」「驳回」「回复」中文指令。桥接会重新读取当前卡片并核对唯一编号。原生 CLI 的安全授权请在对应终端完成。IM 接口没有发起提交、运行 Shell 或读取文件的命令。任务本身可以驱动有权限的 Agent，请确保授权范围可信。

使用 `node --test bridge/test.mjs` 离线检查命令、来源过滤、时间限制、去重、审批目标与线程转发。测试不连接厂商服务器。
