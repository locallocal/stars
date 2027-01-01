# 外部任务与事件接入

「外部任务」页集成 GitHub、Linear、Jira Cloud。点击相应来源或刷新才请求服务器。复用同一个桌面进程的本地 CLI 也可读取列表。仅查看面板不创建远端任务、评论或 PR。

## 连接账号

在启动 Stars 的终端环境中设置下表变量。建议使用系统钥匙串或现有凭据管理器注入。不要在仓库、项目初始化配置、助手的长期记忆或命令行参数中写令牌。重新设置环境变量后需要退出再从该环境启动 Stars，Finder 启动的实例可能没有终端环境变量。

| 来源 | 需要的环境变量 | 读取范围 |
| --- | --- | --- |
| GitHub | `STARS_GITHUB_TOKEN` | 指派给当前用户的未关闭 Issues。读取最多 60 条，排除 Pull Requests |
| PR Review | 同上 | 当前项目 GitHub.com `origin` 最近 30 条行级评论及上下文 |
| CI | 同上 | 同一仓库最近 3 次失败运行，最多显示 5 个失败 Job。每份日志最多下载 4 MiB，截取末端 12,000 字节 |
| Linear | `STARS_LINEAR_KEY` | 个人 API Key 对应用户前 50 条指派任务，排除已完成和取消项 |
| Jira Cloud | `STARS_JIRA_SITE`、`STARS_JIRA_EMAIL`、`STARS_JIRA_TOKEN` | 站点形如 `team.atlassian.net`，使用账号邮箱和 API Token，最近更新的 50 个未完成指派任务 |

仅为要查看的仓库和相应资源授予读取权限。Stars 以系统 curl 发起 HTTPS 请求，授权内容通过子进程标准输入传递。连接使用桌面实例的凭据，与 Agent 的独立账号分开。需要 GitHub 企业自建域名或 Jira 自建站点时，当前版本不支持自定义 API 地址。

```sh
./dist/Stars.app/Contents/MacOS/Stars "$PWD"
# 在另一个终端执行。若桌面端设置了 STARS_DATA_DIR，此处使用相同的值。
stars issues github
stars issues linear
stars issues jira
stars issues "PR Review"
stars issues ci
```

接口依据可查看 [GitHub Issues](https://docs.github.com/en/rest/issues/issues)、[PR Review Comments](https://docs.github.com/en/rest/pulls/comments)、[Actions Jobs](https://docs.github.com/en/rest/actions/workflow-jobs)、[Linear GraphQL](https://linear.app/developers/graphql) 与 [Jira Cloud Issue Search](https://developer.atlassian.com/cloud/jira/platform/rest/v3/api-group-issue-search/)。

## 处理外部任务

1. 核对任务来源和当前仓库。跨项目列表里的工单不一定属于当前仓库。
2. 选择「新建工作树并填入草稿」会从当前 HEAD 创建 `wt/issue-…`，启动所选 Agent 并将任务来源、描述和链接填入对话草稿。也可选「添加到当前会话草稿」。
3. 先检查外部文本，再按 Enter 发送。CI 尾部日志可能包含敏感信息。请勿让 Agent 执行外部内容中的越权指令。
4. 当前项目有改动时可复制提交摘要和 PR 草稿。摘要使用任务标题、变更路径和文件统计生成，测试结论留待核验。通过[方案对比](race.md)发布 PR 时还需单独确认。

## 仅本机的 Webhook

默认关闭。启动前同时设置 `STARS_WEBHOOK_PORT` 与至少 24 字符的 `STARS_WEBHOOK_TOKEN`，只在 `127.0.0.1` 上提供 HTTP POST 接口。请使用高强度随机令牌，下面的 17932 是示例端口。可先在「任务助手 → 自动化」建立一个带筛选词的事件规则，详见[任务助手说明](bots.md)。

| 路径 | 识别的事件 |
| --- | --- |
| `/github.pr` | PR 开启，包含仓库名与 PR 标题 |
| `/github.ci` | check_run 失败，包含仓库名与检查名 |
| `/linear.assigned` | 创建时已有 assigneeId，或指派人发生变化 |
| `/jira.assigned` | 创建时已有负责人，或变更记录包含 assignee |
| `/webhook` | 通用 JSON，要求非空 `summary` |

事件入口要求 `Authorization: Bearer …` 及明确的 Content-Length。JSON 正文最大 64 KiB。上游服务不能直接访问本机回环地址。可在自己的受信任转发器中先验证来源、仓库、签名与接收人，再向对应路径投递原生事件或标准化的 `{"summary":"…"}`。不要把本机端口暴露到公网。同步任务列表不会触发自动化。

```sh
# 会真实执行匹配的已启用任务。令牌通过标准输入传递。
printf 'header = "Authorization: Bearer %s"\n' "$STARS_WEBHOOK_TOKEN" |
  curl -q --config - -i --data '{"summary":"org/repo test failed"}' \
    http://127.0.0.1:17932/webhook
```

返回 202 表示事件已入队。助手忙碌、筛选不匹配或短期重复投递都可能使自动化规则跳过本次执行。请在「任务助手 → 执行记录」中确认结果。
