# Blip：全平台原生 SFTP / FTP 客户端

> 文件传输，不该是一次提心吊胆的等待。

Blip 是一款支持 macOS、Windows、Linux、iOS 和 Android 的全平台原生 SFTP / FTP 客户端。
桌面端提供熟悉的双栏文件管理体验，移动端则针对触屏、系统文件选择器和安全区进行了适配；
各平台共享安全连接、断点续传、目录传输、冲突处理、局域网发现和内置 SFTP 服务等核心能力。

![Blip 工作区](docs/workspace.png)

## 传文件，也可以很顺手

还在不同窗口之间反复切换？还在担心大文件传到一半断线？或者误覆盖服务器上的重要文件？

Blip 希望把这些麻烦留在后台：

- 左侧浏览本机，右侧浏览服务器，文件位置一目了然。
- 连接栏可切换 SFTP 与普通 FTP；FTP 默认使用 21 端口、密码认证和被动模式。
- 从系统文件管理器直接拖入文件或文件夹，松手即可上传。
- 大文件分块传输，实时显示进度、速度，并可随时取消。
- 文件密集目录自动使用多连接并发；多张物理网卡可同时参与上传。
- 网络中断后自动重连，并从安全的临时文件继续上传。
- 遇到同名文件时，由你选择续传、安全覆盖或跳过。
- 内置局域网 SFTP 与 HTTP 文件共享服务，让手机、平板或另一台电脑直接向本机传文件。

没有复杂命令，也不会用浏览器弹窗打断操作。所有确认都在应用内模态框中完成。

## 不只是“能传”，更要“传得安心”

### 主机身份，先确认再连接

首次连接时，Blip 会展示服务器算法与 SHA-256 主机密钥指纹。你可以仅信任本次连接，
也可以保存到标准的 `~/.ssh/known_hosts`。如果服务器密钥发生变化，应用会明确警告并
默认拒绝连接。

普通 FTP 不提供传输加密或服务器身份校验，只适合受信任的局域网或兼容旧设备；公网连接请优先使用 SFTP。

### 一份主密码保护的配置

首次启动时，Blip 会要求设置主密码。收藏、应用设置、连接密码和私钥口令统一经 age
加密后保存在 `~/.ssh/blip.toml`。同时生成 `~/.ssh/.blip-unlock-key`（Unix 权限为 `0600`），
并绑定本机机器标识和当前用户，用于像 MobaXterm 的“只在新账户或新电脑询问”模式一样自动解锁；主密码不会明文写盘，
也不会调用 macOS Keychain、Windows Credential Manager 或 Linux Secret Service。
旧配置升级后只需再输入一次主密码，后续启动会自动解锁。将 `blip.toml` 复制到其他电脑后，
必须输入原主密码；验证成功后，新电脑会生成自己的本机解锁信息。
首次创建时会迁移旧版收藏和应用设置；旧版系统凭据库中的密码不会读取，需要连接时重新输入。
同时支持私钥认证，留空私钥路径即可自动查找常用密钥：

```text
~/.ssh/id_ed25519 → ~/.ssh/id_ecdsa → ~/.ssh/id_rsa
```

### 原文件，不到最后一刻不动

上传和下载不会直接覆盖目标。数据先写入旁边的 `.filepart`，完整传输后再替换正式文件：

```text
源文件 ──64 KiB 分块──▶ target.filepart ──完成后替换──▶ target
```

即使传输取消或意外断线，原目标仍会尽可能保持完整，半成品则留作下一次续传。

### 让这台电脑也能接收文件

Blip 启动时会同时启动一个局域网 SFTP 服务，默认监听 `2022` 端口；如果该端口已被
占用，会自动改用一个空闲端口。点击窗口底部的 `SFTP · 地址:端口` 即可查看并复制连接命令
和登录密码；登录用户名固定为 `zy`，默认密码为 `88888888`。也可以在“设置”中切换为
手动密码；手动密码同样保存在主密码保护的 `~/.ssh/blip.toml` 中。

共享目录默认是当前用户主目录，也可以在“设置”中选择其它文件夹，保存后立即生效。服务只
允许访问该共享目录以内的文件，退出 Blip 后自动停止。默认密码仅适合可信局域网内的临时传输，
不应把该端口直接暴露到公网。

不能安装 Blip 的设备可以直接使用浏览器：桌面端和移动端都会启动 HTTP 文件共享服务，默认监听
`1986` 端口，可在“设置”中修改。桌面端点击窗口底部的 `HTTP · 地址:端口`、移动端打开设置页，均可查看二维码并复制访问地址和登录
信息。网页支持目录浏览、点击文件名直接访问、文件下载、拖放上传，以及通过“选择文件夹”保留目录结构上传；遇到
同名文件时使用页面内模态框选择跳过、覆盖或全部覆盖。HTTP 与 SFTP 共用共享目录、用户名和
密码；手机浏览器不支持原生目录选择时，可输入文件夹名称后多选文件上传。两种服务都只应在
可信局域网中使用。Android 前台服务可维持后台接收；iOS 切到后台后可能被系统暂停，应保持 Blip 在前台。

### 自动发现同一局域网里的 Blip

连接栏的雷达按钮会列出在线的 Blip 设备，选择一项即可回填 IP、端口和登录用户名。每台
设备首次启动时生成并持久化一个 UUID。可在“设置”中填写可选的发现用户名：填写后其他设备
显示 `用户名~IP:端口`，留空则显示系统主机名与 IP；广播不会携带密码。UDP 发现端口也可在
“设置”中修改，使用 UDP 发现的设备需要配置为相同端口。

发现同时走两条链路：

- **UDP 定向广播**：默认监听 `1985/UDP`，每 3 秒重新枚举所有 `Up`、非回环且支持广播的 IPv4 网卡，
  由每个网卡的 IP 和掩码计算定向广播地址，再绑定该网卡源 IP 发送 JSON 心跳；连续 10 秒
  未收到心跳即离线。这样不会因为 Windows 的默认路由或虚拟网卡而把所有广播发到同一路径。
- **mDNS / DNS-SD**：同时注册并浏览 `_blip-sftp._tcp.local.`，由标准服务记录携带 UUID、
  主机名、可选发现用户名和 SFTP 端口。它的代码和协议更标准，在支持 Bonjour/Avahi 的网络里很稳定；但企业
  Wi-Fi、访客网络、VPN 或防火墙可能禁用组播，所以不单独依赖它。

两条链路发现的结果按 UUID 合并。若列表一直为空，请允许 Blip 访问本地网络，并放行
设置中配置的 UDP 发现端口（默认 `1985/UDP`）和 mDNS 的 `5353/UDP`；启用客户端隔离的无线
网络本身不允许设备互相发现。

Blip 支持同时打开多个传输窗口，但整台电脑只运行一套自动发现：第一个实例负责 UDP/mDNS，
其它实例通过仅监听 `127.0.0.1` 的本机协调通道共享同一份在线设备列表，各自的连接与传输
队列仍完全独立。负责发现的实例退出后，存活的其它实例会自动接管。局域网中只广播当前
发现负责实例的内置 SFTP 端口；其它实例因端口占用而启用的随机 SFTP 端口仍可手动连接，
不会重复注册成同一台设备。

## 一个文件夹，也只是一项任务

文件夹里有 5 个文件，还是 500 个文件，传输队列都只显示一项任务。进度按整批汇总，
同时显示已处理/已发现的文件数，一次取消即可停止整批传输。上传会按目录逐层应用
`.gitignore` 规则（包括嵌套规则与 `!` 例外），被忽略的内容不会加入传输队列。

使用字面量 IPv4 地址连接时，Blip 会在后台尝试为其它可到达服务器的物理网卡建立独立
SFTP 连接。最多使用 4 条连接、每条 8 路上传，总并发上限为 32；不可用网卡会自动忽略，
不会延迟主连接进入可用状态。窗口底部会显示当前“上传 N 链路 · M 路”，悬停可查看每条
连接实际绑定的本地 IPv4。

Blip 会保留空目录与隐藏文件，并跳过可能导致循环或越界访问的符号链接。递归下载还会
拒绝 `..`、绝对路径和本地符号链接逃逸，防止异常服务器把文件写到目标目录之外。

![右键菜单](docs/context-menu.png)

## 文件冲突，把决定权交给你

发现远端已有同名文件或残留的传输片段时，Blip 会在写入任何新数据前暂停任务：

- **断点续传**：只有半成品的内容身份与当前源文件一致时，才从已有 `.filepart` 继续。
- **安全覆盖**：重新写入临时文件，完成后再替换目标。
- **跳过**：保留现有文件，不启动传输。

同一个选择也可以应用到本次会话的后续冲突，不必面对一连串重复确认。

![上传冲突模态框](docs/upload-conflict.png)

## 日常操作，一看就会

| 你想做什么 | 怎么操作 |
| --- | --- |
| 浏览目录 | 双击文件夹，或点击面包屑快速跳转 |
| 返回上一级 | 双击 `..`，或点击标题栏 ↑ |
| 上传文件/文件夹 | 右键本地项目，或从系统文件管理器拖到右侧 |
| 下载文件/文件夹 | 右键远端项目并选择下载 |
| 编辑远端文件 | 双击打开，保存后自动同步 |
| 管理远端项目 | 右键新建目录、重命名或删除 |
| 查看传输状态 | 在底部队列查看进度、速率与结果 |

## 现在就试试

桌面端需要 Rust 工具链，支持 macOS 12+、Windows 10+ 以及使用 X11/Wayland 的桌面 Linux：

```bash
cargo run
```

移动端支持 iOS 16+ 和 Android 8+（API 26+），构建和真机运行方法见
[`mobile/README.md`](mobile/README.md)。

没有现成的 SFTP 服务器？项目内置了一个只使用内存文件系统的演示服务器：

```bash
cargo run --features demo-server
```

应用会自动连接到本机回环地址。首次连接选择“仅本次信任”，即可体验目录浏览、上传、
下载、续传、取消和冲突处理；退出后演示数据自动消失，也不会污染 `known_hosts`。

## 原生体验，也有清晰边界

Blip 使用 GPUI Kit 构建界面，SSH/SFTP 操作则运行在独立 Tokio 线程中。UI 与网络层
只通过消息通信，让目录读取和大文件传输不会堵住渲染线程。

当前版本仍有这些限制：

- 目录上传复制安全的相对符号链接；越界链接和下载侧符号链接仍会跳过。除 `.gitignore` 外，暂不支持自定义排除规则。
- 本地删除会进入系统回收站；远程删除是永久操作，执行前会用应用内模态框确认。
- 本机解锁密钥丢失或更换电脑后，仍必须使用原主密码；Blip 不提供密码找回或系统凭据库回退。
- FTP 暂不支持 FTPS、SSH 私钥、公钥部署、多网卡并行上传和自动重连；FTP 上传冲突只提供安全覆盖或跳过，避免按长度误续传不同内容。
  对外分发仍需要 Developer ID 签名和公证。

## 构建与测试

```bash
scripts/build.sh                # macOS 上构建 macOS、Windows x64、Linux x64、iOS 和 Android
scripts/build.sh -v 0.2.0       # 指定本次构建版本；下次构建会沿用
scripts/build.sh --mobile ios   # 桌面端 + iOS IPA（仅 macOS）
scripts/build.sh --mobile android # 桌面端 + Android APK（macOS/Linux）
scripts/build.sh --no-mobile    # 仅构建桌面端
scripts/build.sh --no-mobile --no-cross # 只构建当前平台的桌面端
scripts/build.sh -t windows-x64 # 构建 Windows x64 发布包
scripts/build.sh -t linux-x64   # 构建 Linux x64 发布包
cargo test --all-features       # 运行完整测试
```

移动端打包会使用同一个版本号，并只生成产物、不自动安装或启动。产物统一写入 `dist/`；
未设置 `BLIP_DEVELOPMENT_TEAM` 时 iOS IPA 不签名。Android 未配置发布 keystore 时会使用本机
调试证书生成可安装的 `debug-signed.apk`，该包只能用于测试，不能对外发布。iOS 使用 Xcode
自动签名；先在 Xcode 登录开发者账号并安装证书，然后设置 Team ID：

```bash
BLIP_DEVELOPMENT_TEAM=XXXXXXXXXX scripts/build.sh release --mobile ios
```

Android Release 签名信息只从环境变量读取，不会写入生成的 Gradle 工程或仓库：

```bash
BLIP_ANDROID_KEYSTORE=/absolute/path/release.jks \
BLIP_ANDROID_KEY_ALIAS=blip \
BLIP_ANDROID_STORE_PASSWORD='store-password' \
BLIP_ANDROID_KEY_PASSWORD='key-password' \
scripts/build.sh release --mobile android
```

若 key password 与 store password 相同，可省略 `BLIP_ANDROID_KEY_PASSWORD`。

GitHub Actions 会在三个原生构建环境中并行生成桌面端发布包：

- `Blip-<version>-macos-arm64.dmg`
- `Blip-<version>-windows-x86_64.exe`
- Linux 直接输出 `dist/blip`、`dist/install.sh`、桌面入口和 PNG 图标

移动端由本机统一构建脚本根据参数生成 `Blip-<version>-ios-*.ipa`、
`Blip-<version>-ios-simulator-*.zip` 或 `Blip-<version>-android-*.apk`。

Linux 构建完成后直接安装；Wayland/GNOME 会用 `cc.rbo.blip` 的应用 ID 匹配命名图标：

```bash
cd dist
sudo ./install.sh
blip
```

不使用 `sudo` 时会安装到 `~/.local`；已运行的旧进程需要退出后重新启动。

可在 Actions 中手动运行“跨平台打包”，推送 `v*` 标签时也会自动执行。

### 在 macOS 上打包 Windows 和 Linux

Windows x64 用 `cargo-xwin`、LLVM 和 MSVC 目标。首次构建时，`cargo-xwin` 会下载
Microsoft C 运行库和 Windows SDK。项目内置了交叉构建所需的 Direct3D 着色器字节码。

```bash
brew install llvm lld
cargo install cargo-xwin --locked
rustup target add x86_64-pc-windows-msvc
./scripts/build.sh -t windows-x64
```

Linux x64 在 Debian 12 的 `linux/amd64` Docker 容器内编译。Apple Silicon 上的 Docker
需支持运行 `linux/amd64` 容器。macOS 上可用 `brew install docker colima` 准备环境。
当前 Docker 无法连接时，脚本会尝试启动专用的 Colima 实例 `blip-build`，并仅为本次构建使用其
Docker context。已设置 `DOCKER_HOST` 或 `DOCKER_CONTEXT` 时，脚本沿用指定的连接。
构建完成后可通过 `colima stop blip-build` 停止该实例。

Linux x64 主机执行同一命令时会直接使用本机 Rust 和系统图形库。准备好两套构建环境后，在
macOS 上运行 `./scripts/build.sh --no-mobile` 即可一次生成三个桌面平台的发布包。

```bash
./scripts/build.sh -t linux-x64
```

指定 `-t windows-x64` 或 `-t linux-x64` 时，脚本默认构建所选平台的 release 包，并保留
`dist/` 内其他平台的产物。Windows 输出
`dist/Blip-<version>-windows-x86_64.exe`，已嵌入应用图标、使用 GUI 子系统并静态链接
Visual C++ 运行库。Linux 输出
`dist/Blip-<version>-linux-x86_64.tar.gz`，内含可执行文件、安装脚本、桌面入口和 PNG 图标。
容器构建的 Linux 包需要 glibc 2.35 或更新版本。

在 Windows 上原生构建时，安装 Rust、Visual Studio C++ Build Tools、Windows SDK 和
Git for Windows，再在 Git Bash 中运行 `./scripts/build.sh -t windows-x64`。

应用会在最右下角显示版本号，并在启动后异步检查 GitHub Releases。发现新版本时会用应用内
模态框提示，可直接打开发布页下载当前平台的新版本；检查失败不会影响连接和传输。

测试覆盖真实进程内 SSH/SFTP 协议链路、文件与目录传输、断点续传、取消、冲突处理及路径
逃逸防护。

---

**Blip —— 让每一次连接都看得见，让每一次传输都留有余地。**
