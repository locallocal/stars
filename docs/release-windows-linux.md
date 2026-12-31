# Windows 与 Linux 桌面分发

两个平台均在目标系统原生编译，版本由 `Cargo.toml` 和 `Cargo.lock` 确定。命令从仓库根目录执行。脚本只生成本地文件。开发构建必须显式选择未签名模式，输出放在单独的 `unsigned` 目录。

## Linux

支持原生 x86_64 和 aarch64 GNU/Linux。准备 Rust stable、C/C++ 编译器、binutils、pkg-config、Python 3、GNU tar、gzip 和 OpenSSL。GPUI 默认构建 X11、Wayland 两套后端，需 X11、XCB、xkbcommon、xkbcommon-x11、Wayland、fontconfig 和 FreeType 开发文件。运行时需要 Vulkan 驱动、可用桌面会话及字体。建议安装 xdg-desktop-portal 及对应桌面后端。

Ubuntu / Debian 的构建机可准备以下依赖，具体包名取决于发行版。

```sh
sudo apt-get install build-essential clang pkg-config python3 libx11-dev libxcb1-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev \
  libfreetype6-dev libssl-dev libvulkan1 openssl dpkg-dev desktop-file-utils
scripts/linux/build.sh --check --unsigned
scripts/linux/build.sh --unsigned --deb
```

当前 `ghostty-vt-sys` 锁定 libghostty-vt 1.0.1，Linux 源码构建需 Zig 0.17.x。设置 `ZIG` 可选择可执行文件。已有匹配 ABI 的静态库时，可通过 `GHOSTTY_VT_LIB_DIR` 指向含 `libghostty-vt.a` 的目录，并用 `GHOSTTY_VT_LIB_SHA256` 指定可信摘要。`--offline` 要求 Cargo 依赖已缓存。离线源码方式还要预置 `GHOSTTY_SOURCE_DIR` 和 `GHOSTTY_ZIG_SYSTEM_DIR`，后者含发布包对应的 Zig 依赖。

### 签名与验证

使用独立保管的 RSA 或 ECDSA 私钥及对应公钥。脚本用 SHA-256 为每个产物生成分离签名，在输出前再次验证。验证只需受信任渠道获取的 PEM 公钥、包和同名 `.sig` 文件。[OpenSSL dgst 命令说明](https://docs.openssl.org/3.0/man1/openssl-dgst/)

```sh
STARS_SIGNING_KEY=/secure/stars-release.pem \
STARS_VERIFY_KEY=/trusted/stars-public.pem \
scripts/linux/build.sh --deb
scripts/linux/verify.sh dist/linux/x86_64/stars-1.0.0-linux-x86_64.tar.gz /trusted/stars-public.pem
scripts/linux/verify.sh dist/linux/x86_64/stars-1.0.0-linux-x86_64.deb /trusted/stars-public.pem
```

默认生成带 `usr/bin`、桌面入口、图标和使用说明的 tar.gz。加 `--deb` 同时生成 Debian 包。在与目标发行版及 glibc 相符的机器上构建。验证成功后可用 `sudo apt install ./dist/linux/x86_64/stars-1.0.0-linux-x86_64.deb` 安装。使用 tar 包时可解压到单独目录，直接执行其中的 `usr/bin/stars-desktop`。调用 CLI 用 `usr/bin/stars`。

### X11 与 Wayland

桌面启动器按照现有环境自动选择，GPUI 优先使用 `WAYLAND_DISPLAY`。仅需调试时单次覆盖，不改动登录环境。

```sh
STARS_DISPLAY_BACKEND=x11 stars-desktop
STARS_DISPLAY_BACKEND=wayland stars-desktop
```

X11 需有效的 `DISPLAY`，Wayland 需有效的 `WAYLAND_DISPLAY` 与会话套接字。没有图形环境请使用无头服务。若启动失败，先检查 `ldd /usr/bin/stars` 是否缺库、Vulkan 驱动与当前会话的显示权限。

## Windows x64

在 64 位 Visual Studio Developer PowerShell 中准备 Rust stable MSVC、C++ 工具、Windows SDK、Inno Setup 6.3 或更新版本。保证 `cl.exe`、`rc.exe`、`cargo.exe`、`rustc.exe` 可执行。`ISCC.exe` 可加入 PATH，或通过 `-InnoCompiler` 指定。构建使用工具链自带的 `rust-lld.exe` 与经过上游校验的 Windows Ghostty 静态包。[Inno Setup 命令行编译器](https://jrsoftware.org/ishelp/topic_compilercmdline.htm)

```powershell
.\scripts\windows\build.ps1 -Check -Unsigned
.\scripts\windows\build.ps1 -Unsigned
```

输出位于 `dist\windows\x64` 或其 `unsigned` 子目录，包含当前用户安装包 `*-setup.exe`、便携 ZIP 及 `SHA256SUMS`。安装包写入用户的 LocalAppData，创建开始菜单入口。便携包解压后进入 Stars 目录。`-Offline` 用于已缓存的 Cargo 与 Ghostty 依赖，请将 `GHOSTTY_RELEASE_DIR` 指向含 `ghostty-vt-1.0.1-x86_64-windows-gnu.zip` 的目录，或提供本地 `ghostty-vt-static.lib` 与受信任摘要。Windows 证书链验证由系统完成，可能需要已缓存的信任资料。

`portable-pty` 默认使用系统 ConPTY。可选 `-ConPtyDirectory C:\approved\conpty-x64` 接收已获授权、来源可信且版本匹配的 `conpty.dll`、`OpenConsole.exe` 和 `LICENSE.txt`。脚本检查两个文件的架构及 Microsoft 签名，随应用一起安装。如需从捆绑版本切换到系统版本，请先卸载原捆绑版本，避免遗留同名 DLL。

### Authenticode 和离线验签

从当前用户 `Cert:\CurrentUser\My` 证书存储选择带私钥的代码签名证书，通过 SDK 的 SignTool 对应用和安装包执行 SHA-256 Authenticode 签名及验证。`-CertificateThumbprint` 是用于选择证书的 40 位指纹。需要可信时间戳时显式提供 HTTPS RFC 3161 服务地址，默认不使用外部时间戳。[Microsoft SignTool](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)

```powershell
.\scripts\windows\build.ps1 -CertificateThumbprint $env:STARS_CERT_THUMBPRINT
.\scripts\windows\verify.ps1 -Directory .\dist\windows\x64 -CertificateSha256 $env:STARS_TRUSTED_CERT_SHA256
```

签名构建另生成 `SHA256SUMS.p7s`。离线验证需同时提供安装包、ZIP、清单及其签名，外加通过独立可信渠道获得的 **64 位证书 SHA-256 指纹**。验签先核对 CMS 签名和固定证书，再逐个核对文件哈希。离线流程不查询实时吊销信息，不会执行下载的安装包。在线发布验收可另运行 `signtool verify /pa /v <安装包路径>` 检查系统信任策略。[Microsoft SignedCms.CheckSignature](https://learn.microsoft.com/en-us/dotnet/api/system.security.cryptography.pkcs.signedcms.checksignature?view=netframework-4.8.1)

## 验收范围

每个架构分别检查签名、安装、首次启动、本机 PTY、中文输入、窗口缩放、终端退出回收及卸载。在隔离目录用复制件做篡改检测，失败时立即停止安装。macOS 的 Swift/WebKit 预览宿主和 Unix 上的 `stars attach` 服务端路径不会通过这两个打包脚本移植到 Windows。发布前需要在各目标系统完成实际签名与运行验收。
