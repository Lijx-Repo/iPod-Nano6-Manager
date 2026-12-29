# iPod nano 6 Manager 1.3.0

原生 Windows x64 的 iPod nano 第 6 代曲库管理器。发布包同时包含 WinForms 管理器和可独立运行的 Windows 原生 `ipodkit` 命令行工具。使用发布包不需要 WSL、Linux、iTunes、Python、.NET SDK 或单独安装 Rust。

## 在另一台电脑上开始使用

1. 解压整个 `iPod-Nano-6-Manager-1.3.0-win-x64.zip`，不要只复制里面的一个文件或从压缩包内直接双击。
2. 用支持数据传输的 USB 线连接 iPod nano 6，并保持 iPod 屏幕解锁。
3. 双击 `iPod Nano 6 Manager.exe`。Windows 10/11 x64 自带所需的 .NET Framework 4.x，无需安装运行库。
4. 程序自动识别设备并读取曲库，不需要指定盘符。

如果 iPod 之前绑定的是 Apple 的 `AppleIPod` 驱动，或者 Windows 把它识别成了其他驱动，状态卡片会提示需要选择 USBSTOR 驱动，程序会自动发起一次驱动切换。Windows 会弹出 UAC 管理员确认；选择“是”后，程序调用系统自带的 `USBSTOR` 驱动并等待曲库盘符出现。

如果取消了 UAC，程序不会反复弹窗。可从“设备”菜单选择“切换为 USBSTOR 驱动…”重试，也可以拔出 iPod 后重新插入。切换成功后，驱动状态会显示“USBSTOR 已就绪”。

首次启动时，内嵌的 7 个管理后端会解压到：

```text
%LocalAppData%\iPodNanoManager\backend-1.3.0.0
```

该目录只保存本程序自己的原生 Windows 后端，不调用 WSL 或任何 Linux 程序。

## 驱动选择

管理器访问曲库需要 Windows 的 USB 大容量存储驱动 `USBSTOR`。Windows 10/11 已内置 `%SystemRoot%\INF\usbstor.inf`，发布包不附带任何第三方驱动二进制。

- **USBSTOR（推荐，也是默认自动选择）**：让 iPod 显示为可用盘符，供本管理器和 `ipodkit` 读写。盘符可以是任意字母。
- **AppleIPod（可选恢复）**：仅当这台电脑已经安装 Apple 的 iPod 驱动包时，“设备”菜单才会提供“恢复 Apple 驱动…”。选择它后，本管理器不能读取曲库；请使用 Apple 的软件。

切换只改变该 iPod 设备当前选用的驱动，不卸载 Apple 驱动包，也不会删除音乐。Apple 的专有驱动没有包含在发布包中，也不会由程序联网下载。更多细节见发布包内的 `drivers/README.md`。

## 导入与维护

- 点击“添加音频”或“添加文件夹”，也可以把 `.mp3`、`.m4a` 或包含它们的文件夹直接拖进窗口。
- 支持 MP3，以及 M4A 中的 AAC、Apple Lossless（ALAC）。一次导入会作为批次更新音频、`iTunesCDB`、SQLite 曲库和两处 HashAB 签名。
- 在列表中选择曲目后可以删除；清空曲库要求两次确认。
- “诊断”只读检查曲库结构、SQLite 一致性和 HashAB 状态。
- “安全弹出”调用 Windows 卷弹出接口。看到完成提示后再拔出 USB。
- 读取时曲库状态显示“有效”或“异常”；导入后应等待完成提示再操作设备。

不要直接把音频文件拖进资源管理器里的 `iPod_Control\Music`。那只会复制文件，iPod 不会把文件登记进曲库。请使用本管理器或发布包内的 `ipodkit`。

批量写入期间不要拔出设备、让电脑休眠或强制结束程序。写入前建议先备份重要音乐；本项目不包含任何真实设备的数据库、序列号文件或音乐备份。

## 界面、帮助与关于

主窗口使用系统原生标题栏，不再绘制深色品牌标题区。标题栏下方是传统菜单栏，保留状态卡片、常用操作工具栏、曲库列表、操作日志和状态栏。

- **文件**：添加音频、添加文件夹、包含子目录选项、安全弹出和退出。
- **编辑**：删除所选曲目、清空曲库。
- **视图**：刷新设备、打开设备目录、曲库诊断。
- **设备**：显示当前驱动状态，并提供“切换为 USBSTOR 驱动…”及条件可用的“恢复 Apple 驱动…”。
- **窗口**：最小化、最大化/还原和关闭窗口。
- **帮助**：使用帮助（F1）、驱动与连接、故障排查和关于窗口。

每个操作只在菜单中出现一次，常用按钮仍保留在工具栏。帮助窗口提供快速开始、导入与曲目管理、驱动与连接、安全弹出与日志、故障排查、菜单与快捷键六个主题，可复制当前页。关于窗口显示版本、运行环境、功能与第三方组件，可复制版本信息或打开项目主页。

## 发布包内容

```text
iPod Nano 6 Manager.exe        WinForms 管理器，内嵌 GUI 所需后端
ipodkit\                      9 个可独立运行的 Windows x64 原生 EXE
drivers\README.md             驱动选择与排错说明
使用说明.md                    本文件
LICENSE.txt / NOTICE.md        许可证与第三方声明
licenses\hashab-UNLICENSE.txt   内置 HashAB 实现的 Unlicense 原文
licenses\MIT-upstream.txt      上游 ipodkit 的 MIT 许可证原文
build-info.txt                 版本、构建时间和 GUI SHA-256
SHA256SUMS.txt                 除自身外所有发布文件的 SHA-256
```

`ipodkit` 目录中的命令是：`ipodkit-info`、`ipodkit-list`、`ipodkit-add`、`ipodkit-remove`、`ipodkit-clear`、`ipodkit-check`、`ipodkit-volume`、`ipodkit-edit`、`ipodkit-playlist`。它们的用法见 `ipodkit\README.md`。

## 从源码原生构建（不使用 WSL）

构建机和日常使用机器不同。只有修改源码重新编译时需要以下工具；直接使用发布包不需要。

准备项：

- Windows 10/11 x64
- 原生 Windows Rust：`rustup` 的 `stable-x86_64-pc-windows-msvc` 工具链
- Visual Studio Build Tools，勾选“使用 C++ 的桌面开发”以及 MSVC 与 Windows SDK
- .NET Framework 4.x 自带的 `csc.exe`（Windows 自带）

在仓库根目录的 PowerShell 中运行：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\gui\build.ps1 -Clean -BuildBackend -Package
```

`build-backend.ps1` 在 Windows 本机定位 `cargo.exe`、`vswhere.exe` 和 `vcvars64.bat`，以 `x86_64-pc-windows-msvc` 目标、静态 C 运行库编译原生 PE 可执行文件；它不会调用 `wsl.exe`。构建完成后，后端位于 `gui\src\IpodGui\backend\win-x64`，管理器位于 `gui\dist\iPod Nano Manager`，可分发目录和 ZIP 位于 `release`。

只重编管理器并复用已经存在的原生后端：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\gui\build.ps1 -Clean
```

HashAB 的 C 源码使用标准 `memcpy`/`memset` 和可移植的数组参数声明，MSVC 与 GCC/Clang 都可编译。Rust 回归测试可在已加载 MSVC 环境的命令行中运行 `cargo test --release --target x86_64-pc-windows-msvc`。

## 故障排查

- **一直显示“等待连接 iPod”**：换一根支持数据的 USB 线，确认 iPod 已解锁并在正常播放器模式连接。程序只处理 `VID_05AC&PID_1266`；恢复模式或 DFU 模式不属于曲库管理范围。
- **显示需要选择 USBSTOR，但取消或关闭了 UAC**：从“设备”菜单选择“切换为 USBSTOR 驱动…”，或重新插拔。
- **USBSTOR 正在加载超过十几秒**：先等待程序自动刷新；仍无盘符时重新插拔，必要时重启 Windows 后再连接。Windows 更新偶尔会要求重启完成驱动安装，程序会明确提示。
- **想回到 iTunes**：如果 Apple 驱动包仍在，从“设备”菜单选择“恢复 Apple 驱动…”并在 UAC 中确认。之后重新插拔 iPod。
- **出现“ArtworkDB 没有参考图像”**：清空曲库后封面模板可能暂时缺失，这不阻止音频导入。
- **SmartScreen 提示未知发布者**：当前发布物未做商业代码签名。请核对 `SHA256SUMS.txt` 或 `build-info.txt` 中记录的 SHA-256 后再运行。

## 已知限制与验证范围

- 仅支持 Windows x64 和 iPod nano 第 6 代正常 USB 模式；不刷写固件、不处理恢复/DFU 模式，也不支持其他代 iPod 或其他 Apple 设备。
- 驱动操作仅限于 Windows 已经枚举到的 `USB\VID_05AC&PID_1266`；不会修改其他 USB 设备。
- 发布构建已在无 WSL 环境中原生编译并验证后端启动、设备枚举查询、内嵌资源解压和校验值。开发机验证时没有连接 iPod，因此真实插入、驱动重启及曲库写入仍需在连接设备的电脑上评估。
- `ipodkit` 上游的 libgpod 不能可靠写入 nano 6 的压缩数据库；本项目直接维护 `iTunesCDB`、SQLite 与 HashAB。不要混用只支持旧款 iPod 的工具。

## 许可证

本 fork 的新增修改采用 MIT + NO CLAUDE License（MITNC-1.0）。上游 `ipodkit` 代码与文档保留 MIT License，原文见发布包中的 `licenses/MIT-upstream.txt`。`third_party/hashab` 来自 `dstaley/hashab`，采用 Unlicense。完整声明见发布包中的 `NOTICE.md`。
