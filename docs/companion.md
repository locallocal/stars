# Stars 移动端

在浏览器、iOS 或 Android 上查看工作台任务和会话，向任务助手分配任务，处理人工审批，审阅已暂存的 Git 变更。三端共用 `mobile/web`，应用内不加载远端网页。原生客户端分别通过 Swift 和 Java 与已配对的主机通信。

## 界面语言

在配对页右上角或配对后的铃铛设置中，点击国旗和语言名称，选择简体中文、Français、English、日本語、한국어 或 Deutsch。每台设备或浏览器单独保存选择。切换语言会同步调整语音输入的识别语言，已输入的草稿和主机返回的内容保持原文。

## 配对

**仅在本机试用**时，在 Stars 桌面端打开「设置 → 移动端连接」，开启远程访问，再点击「生成配对码」。也可在同一台电脑上执行以下命令。

```sh
stars remote start
stars pair
```

使用同一台机器的浏览器打开 `http://127.0.0.1:7827/`，填写配对码和便于辨认的设备名称。此地址只指向浏览器所在机器。

**从手机连接**时，需要手机可访问的 HTTPS 入口。在同一局域网、私有组网或加密中继中配置可信的 HTTPS 反向代理。以下示例用占位域名演示独立守护进程的启动方式，请换为自己的 HTTPS 源地址。

```sh
STARS_PUBLIC_ORIGIN=https://stars.example.com stars daemon --listen 127.0.0.1:7827
```

保持进程运行，在同一主机的另一个终端执行 `stars pair`。桌面端也能作为服务端，在启动桌面程序前提供相同的 `STARS_PUBLIC_ORIGIN`，再执行 `stars remote start`。同一个数据目录同时只运行一个主进程。

- 代理将该 HTTPS 站点的根路径和 `/api/` 转到主机回环端口，保留外部 Host、Origin 与 Authorization。上游请求需要定长正文。不要将其他应用、第三方脚本或用户可上传的内容托管在这个源下。
- 原生应用输入根地址，例如 `https://stars.example.com`。证书必须通过系统验证。客户端拒绝 HTTP、跳转、嵌入用户名密码和带子路径的主机地址。使用受控网络和可信代理，避免把认证头、配对码、操作正文写入代理日志。
- 8 位配对码仅能使用一次，3 分钟过期，连续 5 次失败后重新生成。每台客户端单独获取授权。配对授予访问工作台及执行审批、分配任务、回复和提交的权限，请只配对自己信任的设备。
- 原生应用可点顶栏主机名继续添加主机，使用筛选条在各主机和汇总视图之间切换。PWA 每个站点独立配对，其他主机需分别访问各自地址。
- 点主机名选择「解除配对」撤销本机令牌。若主机不可达，可以先清除本机凭据。遗失设备、在离线时清除凭据或直接替换旧配对后，请在主机使用 `stars devices` 确认设备并执行 `stars revoke ID` 撤销不再使用的授权。`stars remote stop` 可关闭远程访问。

## 日常操作

| 页面 | 用法 |
| --- | --- |
| 动态 | 查看待办请求、请求正文与变更量，点会话名进入详情。对任务编排中的人工审批请求，可以批准、驳回或补充指示，补充后仍要明确批准。助手的答复与授权按事件类型分别处理。标为「需在终端核对」的安全确认回到原终端操作。 |
| 任务助手 | 选择已启用的助手，点击「分配任务」，填写任务并发送。执行时使用主机上该助手绑定的项目、账号与 Agent。 |
| 会话 | 查看会话摘要、状态、费用和变更，向运行中的 Agent 发送文字或语音转写。普通 Shell 不提供远程输入。 |
| 用量 | 查看已上报的会话用量、费用、5 小时和 7 天额度与历史动态。点击主机旁的账号名切换默认账号，已有进程不受影响。 |

任务卡的增删量可包含未暂存改动。点击「变更」查看的是当前工作树的 **Git 暂存区**。先在工作台暂存希望提交的变更，再在手机核对分支、逐行变更和提交说明，最后确认提交。主机校验分支和已审阅的版本。暂存内容变化、检测到敏感内容、二进制或超限时，回工作台重新检查。此操作不推送到远端。

语音仅用于填入可编辑的草稿，提交前请检查识别结果。iOS 和 Android 优先请求系统离线识别，可用性由设备决定。系统语音服务和浏览器听写可能联网。没有麦克风权限或识别接口时，可使用键盘听写或文字输入。

### 通知与连接限制

点击顶栏铃铛开启系统通知。首次读取建立事件基线，后续新增的待办请求和任务完成会触发本机通知。通知正文省略代码和审批详情，点按后回到「动态」。

页面前台每 8 秒刷新。Android 使用 JobScheduler，iOS 使用 BGAppRefreshTask 尝试后台刷新，按约 15 分钟的最低间隔提交请求，实际时间由系统决定。PWA 在页面运行时检查更新，支持且获准使用 Periodic Background Sync 的浏览器还会尝试后台读取。锁屏、省电、强制退出、浏览器休眠和离线都可能延迟或停止通知。本机提醒不依赖厂商推送凭据，无法保证即时送达。

如需在 PWA 退出后接收提醒，可选用[标准 Web Push](remote.md#web-push)。主机配置 VAPID 和发送程序后，打开已安装 PWA 的铃铛菜单，点「开启即时推送」并授予浏览器通知权限。仅在这一步才向主机登记当前设备的订阅地址和订阅密钥。推送通过浏览器厂商的服务投递通用提示和事件编号，不包含对话、代码或变更内容。点按通知会从原主机重新读取状态并尝试定位对应会话。可在同一菜单点「关闭即时推送」退订。本机提醒与即时推送各自开关，原生应用保留系统后台刷新机制。

## 安装与构建

如果使用现成的 v1.0.0 测试包，`Stars-v1.0.0-android-debug.apk` 是调试签名的 Android 安装包。`Stars-v1.0.0-ios-simulator.zip` 解压后得到供 Xcode 模拟器安装的 `Stars.app`，不能安装到 iPhone 或 iPad 真机。两个包均不包含主机地址、个人账号或配对凭据，需要自行配对。

### Web PWA

守护进程在构建时内嵌应用资源。通过已配置的 HTTPS 地址打开 Stars 移动端，使用浏览器菜单「安装应用」或 iOS 分享菜单的「添加到主屏幕」。支持安装提示的浏览器也可在铃铛菜单安装。

Service Worker 仅缓存静态应用文件。会话、变更、任务正文与 API 响应不写入离线缓存。PWA 在当前站点的 IndexedDB 中保存不可导出的 Web Crypto 密钥和加密令牌，浏览器配置和整个源仍属于同一信任边界。离线时不能审批，应用不会在恢复连接后自动重放操作。

### iOS

用 Xcode 打开 `mobile/ios/Stars.xcodeproj`，选择 Stars 目标。最低版本 iOS 16，支持 iPhone 和 iPad。模拟器构建无需开发者账号。

```sh
xcodebuild -project mobile/ios/Stars.xcodeproj -scheme Stars \
  -destination 'generic/platform=iOS Simulator' -configuration Debug \
  -derivedDataPath mobile/.build/ios CODE_SIGNING_ALLOWED=NO build
```

真机需要在 Signing & Capabilities 选择自己的团队和可用的 Bundle Identifier。凭据保存在仅限本机的 Keychain 中，首次解锁后才可用于后台读取。原生网页由应用包内的 WKWebView 加载，网络请求经过 URLSession。

### Android

最低 API 26，需支持现代 JavaScript 和 HTML 对话框的 Android System WebView。使用 JDK 17 以上、Android SDK Platform 35、Build Tools 36.0.0、Bash 和 zip，不需要在线获取 Gradle 插件。

```sh
export ANDROID_HOME="$HOME/Library/Android/sdk"
mobile/android/build.sh --debug
```

macOS 上可使用 Android Studio 自带的 JBR，其他环境请设置 `JAVA_HOME`。可用 `STARS_ANDROID_API` 和 `STARS_ANDROID_TOOLS` 指向已安装的兼容版本。输出位于 `mobile/.build/android/`。调试构建生成本地开发密钥和 `Stars-debug.apk`，仅用于测试。省略 `--debug` 生成 `Stars-unsigned.apk`，分发前需使用自己的发布密钥签名。凭据由 Android Keystore 保护。WebView 只接收打包的静态资源，主机通信经原生 HTTPS 完成。

## 客户端测试

在项目根目录运行。测试不需要真实账号、配对码或厂商推送证书。构建产物与截屏保存在已排除版本控制的 `mobile/.build/`。

```sh
node mobile/tests/ui.mjs
node mobile/tests/push.mjs
mobile/tests/ios-simulator.sh
mobile/tests/android-emulator.sh
```

- Web 测试使用 Node 22 以上和无头 Chrome，可通过 `CHROME` 指定浏览器路径。在临时配置和回环端口中模拟配对、四个页面、审批事件绑定、回复、语音草稿、分配任务、查看变更与两步提交、账号切换、Service Worker 重载、解除配对及多主机。Web Push 使用模拟订阅、退订、消息与通知点击测试，不连接真实推送厂商。
- iOS 测试创建独立的 iPhone 16 Pro 模拟器，安装并启动应用，截取配对页后移除测试设备。可传入已安装的 iOS Runtime 标识。
- Android 测试使用临时 AVD 和独立 ADB 服务，核对设备名称后才安装调试包。默认使用 `android-37.0/google_apis_playstore/arm64-v8a`，可传入本机 SDK 下其他兼容的 ARM64 系统镜像目录。测试后删除临时设备。

两个模拟器脚本均支持将 `--packaged` 作为首个参数，直接验证项目 `dist/` 下的 v1.0.0 测试包。
