# 虎扑爬虫 (Hupu Crawler)

基于 **Rust** 的虎扑自动化工具，支持 **Windows 桌面端（egui）** 与 **Android 6.0+（Kotlin + Rust JNI）**。

## 功能

- 图形界面：板块预设、URL 自定义、进度条、分板块日志
- **自动回复**：Cookie 登录、楼中楼回复、自定义内容、定时发送
- **私信**：向指定用户发送私信（桌面端完整支持）
- **私信监听**：监听指定 PUID 私信并立即自动回复
- **消息自动回复**：监控主页消息 newList，对指定 PUID 自动楼中楼回帖

## 项目结构（Workspace）

```
crates/
├── hupu-core/      # 共享业务库：HTTP、调度器、配置模型
├── hupu-desktop/   # Windows/Linux 桌面 GUI（egui）
└── hupu-ffi/       # Android JNI 桥接（libhupu_ffi.so）
android/            # Android 原生 UI（Jetpack Compose）
```

## 环境要求

- Rust 1.70+（[rustup.rs](https://rustup.rs/)）
- Windows 10/11（桌面端）
- Android 6.0+ / API 23+（移动端，需 Android SDK + NDK）

## 构建与运行

### 桌面端（Windows exe）

```bash
./build-windows.sh cross
# 输出: target/x86_64-pc-windows-gnu/release/hupu-crawler.exe
```

本地调试：

```bash
cargo run -p hupu-desktop --release
```

### Android 6.0+

**前置依赖：**

```bash
# Rust Android 目标
rustup target add aarch64-linux-android armv7-linux-androideabi

# 推荐：cargo-ndk（自动拷贝 .so 到 jniLibs）
cargo install cargo-ndk

# Android SDK + NDK（Android Studio 安装即可）
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/<version>
```

**一键构建 native 库 + APK：**

```bash
./build-android.sh
# 输出 native: android/app/src/main/jniLibs/
# 输出 APK:   android/app/build/outputs/apk/debug/app-debug.apk
```

**安装到手机：**

```bash
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
```

Android 端架构说明：

- UI：Kotlin + Jetpack Compose（4 个功能 Tab + 分板块日志）
- 核心：`hupu-ffi` 通过 JNI 调用 `hupu-core` 调度器
- 后台：前台服务保持轮询任务不被系统杀掉（Android 6+ Doze 适配）
- 配置：保存在应用私有目录 `files/hupu-config.json`，与桌面端 JSON 格式兼容

> 首版 Android 暂未接入「私信定时发送」UI，其余三项（自动回复 / 私信监听 / 消息回复）已可启动。

---

## 桌面端详细说明

### WSL / Linux 交叉编译为 Windows exe（推荐）

在 WSL 中直接产出 Windows 可执行文件，**无需在 Windows 上安装 Rust**：

```bash
# 前置：Docker 已安装且可运行（docker ps 正常）
./build-windows.sh          # 默认 cross + Docker
# 或
./build-windows.sh cross
```

输出路径：

```
target/x86_64-pc-windows-gnu/release/hupu-crawler.exe
```

复制到 Windows 后双击即可运行（约 7–8 MB，已静态链接依赖）。

**复制到 Windows 桌面示例：**

```bash
cp target/x86_64-pc-windows-gnu/release/hupu-crawler.exe /mnt/c/Users/你的用户名/Desktop/
```

**其他交叉编译方式：**

| 命令 | 依赖 | 说明 |
|------|------|------|
| `./build-windows.sh cross` | Docker + cross | 推荐，WSL 无需 sudo |
| `./build-windows.sh gnu` | `sudo apt install mingw-w64` | 本机 MinGW |
| `./build-windows.sh msvc` | cargo-xwin + clang | MSVC 工具链 |

首次使用 `cross` 会拉取 Docker 镜像 `ghcr.io/cross-rs/x86_64-pc-windows-gnu`，约 1–2 分钟。

### Windows 本地编译

```powershell
cd hupu
cargo run -p hupu-desktop --release
```

发布版：

```powershell
cargo build -p hupu-desktop --release
# 输出: target\release\hupu-crawler.exe
```

### Linux / WSL 本地运行 GUI（调试用）

WSL 需安装 GUI 依赖后才能显示窗口：

```bash
sudo apt install libxcb-render0-dev libxkbcommon-dev libssl-dev pkg-config
cargo run -p hupu-desktop --release
```

## 使用说明

1. 左侧选择预设板块（步行街、NBA 等）或输入 URL
2. 设置最大页数、请求间隔（建议 ≥ 800ms）
3. 可选勾选「抓取帖子详情与回复」
4. 点击 **开始抓取**
5. 完成后可 **导出 CSV / JSON**

### Cookie 与自动回复

1. 在浏览器登录 [虎扑](https://www.hupu.com/)
2. 双击运行 `hupu-crawler.exe`
3. **启动时必须先粘贴 Cookie**，点击「确认并进入」后才能使用其他功能
4. 获取 Cookie：F12 → Network → 任意 `hupu.com` 请求 → Request Headers → 复制 `Cookie` 整行

也可保存到 `config/cookie.txt` 供备份（程序不会自动读取，每次启动仍需手动确认）。

**回复配置示例：**

| 字段 | 值 |
|------|-----|
| 帖子 URL | `https://bbs.hupu.com/641054493-6.html` |
| 目标 pid | `162332` |
| 内容 | `急了` |
| 间隔 | `300`（5 分钟） |

> ⚠️ Cookie 等同登录凭证，勿泄露。频繁自动回复可能触发风控。

### 私信

1. 切换到左侧 **私信** 标签
2. 填写目标用户：**puid**（默认 `118882239`）或 **个人主页 URL**
3. 填写私信内容（每行一条，可轮换）；**发送时会在行尾自动追加序号**，避免重复发送
4. deviceId 已内置默认值，若失效再从浏览器 sendPm 请求复制
5. 点击 **发送一次** 测试，或 **开始定时发送**

| 字段 | 值 |
|------|-----|
| 目标 puid | `118882239` |
| 内容 | 多行文案轮换，行尾自动加数字 |
| 间隔 | `300`（5 分钟） |

> 对方可能关闭私信或需互相关注；相同原文会触发 PC060001，程序已自动加序号规避。

### 消息自动回复

1. 切换到 **消息回复** 标签
2. 选择消息类型（默认 **提到我的**，对应 `tabKey=1`）
3. 填写 **目标 PUID**（每行一个，如 `118882239`）
4. 填写自动回复文案（每行一条，可轮换）
5. 设置轮询间隔（默认 30 秒）
6. 勾选「启动时忽略当前 newList」
7. 点击 **开始监控**

接口：`https://my.hupu.com/message?tabKey=1` → `getMentionedRemindList`

> 仅当 newList 出现新消息，且来自指定 PUID 时，才会楼中楼回帖。

### 用户回帖查询

1. 切换到 **用户回帖** 标签
2. 输入用户主页 URL 或 euid，点击 **查询**

### Win10 闪退 / 无法启动（无显卡环境）

虚拟机、远程桌面等环境通常 **没有 OpenGL 2.0+ 和 Wgpu 适配器**，需安装 **Mesa 软件 OpenGL**：

1. 复制整个 `hupu-crawler-release` 文件夹到 Windows
2. 双击 **setup-mesa.cmd**（或 PowerShell 执行 `.\setup-mesa-windows.ps1`）

3. 双击 **启动.bat** 运行（或双击 `hupu-crawler.exe`）

脚本会下载 Mesa 并将 `opengl32.dll` 等放到 exe 同目录，程序自动使用 CPU 软件渲染。

若已有显卡驱动，可直接双击 exe；程序会先尝试 DirectX，失败后自动回退 OpenGL。

强制指定渲染器：

```cmd
set HUPU_RENDERER=glow
hupu-crawler.exe
```

查看 `hupu-crawler.log` 获取详细错误。

### 分页规则

虎扑列表分页格式：`{板块URL}-{页码}`

- 第 1 页：`https://bbs.hupu.com/all-gambia`
- 第 2 页：`https://bbs.hupu.com/all-gambia-2`

## 项目结构

```
crates/
├── hupu-core/       # 共享业务库
│   ├── models.rs
│   ├── persistence.rs
│   └── crawler/     # HTTP、调度器、API
├── hupu-desktop/    # egui 桌面端
│   ├── main.rs
│   └── app.rs
└── hupu-ffi/        # Android JNI
    ├── lib.rs
    └── runtime.rs
android/             # Compose UI + ForegroundService
```

## 合规提示

- 请遵守虎扑 robots 协议与相关法律法规
- 仅用于个人学习研究，控制频率，勿对服务器造成压力
- 抓取内容请勿用于商业用途或侵犯他人权益

## License

MIT
