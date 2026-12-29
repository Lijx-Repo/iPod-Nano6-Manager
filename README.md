# iPod nano 6 Manager — ipodkit fork

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](LICENSE)

iPod nano 第 6 代的原生 Windows 管理器、Rust 库、C API 和命令行工具。发布包可在 Windows 10/11 x64 上直接运行，不需要 WSL、iTunes、Python 或单独安装 Rust。

本仓库基于 [`tinaut1986/ipodkit`](https://github.com/tinaut1986/ipodkit) 提交 `df0bb04ea62678fc3800a1926acd712700461e03`，保留上游历史。上游 ipodkit 代码与文档继续适用原始 MIT 许可证，原文保存在 [`LICENSES/MIT-upstream.txt`](LICENSES/MIT-upstream.txt)。本 fork 的新增修改采用 MIT + NO CLAUDE License（MITNC-1.0），详见 [`LICENSE`](LICENSE) 与 [`NOTICE.md`](NOTICE.md)。

## 版本 1.3.0 的发布内容

- WinForms 管理器：自动识别 iPod nano 6、固件、容量、曲目和 HashAB 状态；添加 MP3/M4A、删除、清空、诊断、安全弹出。
- 传统 Windows 菜单栏：文件、编辑、视图、设备、窗口、帮助；保留状态卡片、常用操作工具栏、曲库列表、日志和状态栏，不再显示深色品牌标题区。
- 完整的多页使用帮助与关于窗口：覆盖连接、驱动、导入、删除、弹出、故障排查和快捷键，并列出运行环境及第三方组件。
- 驱动选择：检测 `VID_05AC&PID_1266` 的当前 Windows 服务；需要时通过 UAC 提权选择 Windows 自带的 USBSTOR，支持在已安装 Apple 驱动包时手动恢复 AppleIPod。
- 即插即用：每 1.5 秒监测设备/驱动/盘符状态，插入或驱动变化时自动刷新，不会重复提示已取消的 UAC。
- 原生 ipodkit：9 个 x86-64 MSVC EXE 随 ZIP 放在 `ipodkit` 目录，可脱离 GUI 运行；GUI 自身内嵌所需的 7 个管理后端。
- 原生构建链：`gui/build-backend.ps1` 使用 Windows 上的 cargo、MSVC 和 Windows SDK，不调用 WSL。
- 可校验发布：生成便携目录、ZIP、`build-info.txt` 和逐文件 `SHA256SUMS.txt`。

详细使用说明见 [`gui/README.md`](gui/README.md)。发布 ZIP 包含同样的中文说明、驱动说明、CLI 说明、许可证和校验值。

## 运行

从 Releases 下载并完整解压 `iPod-Nano-6-Manager-1.3.0-win-x64.zip`，运行 `iPod Nano 6 Manager.exe`。

不需要预装 iTunes。若 iPod 当前使用 AppleIPod 或其他驱动，程序提示后会自动请求管理员批准，将其切换到 Windows 自带的 USBSTOR（`%SystemRoot%\INF\usbstor.inf`），随后无论 Windows 分配哪个盘符都可读取曲库。Apple 的专有驱动二进制不在发布包内；只有目标电脑本来已安装该驱动包时，“恢复 Apple 驱动”按钮才可用。

程序首次启动只把自己的原生后端解压到 `%LocalAppData%\iPodNanoManager\backend-1.3.0.0`。运行时不调用 `wsl.exe`。

## fork 的关键修改

1. 用 [`dstaley/hashab`](https://github.com/dstaley/hashab) 的 C 实现替换原先未通过官方向量的签名器；HashAB 官方向量通过。
2. 修正 nano 6 HashAB 随机字节恢复逻辑，使既有签名可以重新验证。
3. 支持空曲库/清空后导入第一首曲目，初始化 nano 6 `ArtworkDB` 与 `.ithmb` 模板，并修复悬空播放列表项。
4. 增加 M4A（AAC、Apple Lossless）导入、曲目编辑/播放列表命令、只读诊断、原生 WinForms GUI 与 PowerShell 构建脚本。
5. HashAB C 源码改用标准 `memcpy`/`memset` 和可移植数组参数，支持 MSVC、GCC、Clang；Rust 后端可直接在 Windows MSVC 原生构建并静态链接 C 运行库。
6. 新增驱动状态机、提权驱动选择任务、设备热插拔轮询和离线 `--driver-diagnostics` 报告。

## 从源码构建

构建需要 Windows x64、`rustup` 的 `stable-x86_64-pc-windows-msvc`、Visual Studio Build Tools 的 MSVC/Windows SDK，以及 Windows 自带的 .NET Framework 4.x `csc.exe`。

```powershell
cd gui
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -Clean -BuildBackend -Package
```

脚本用 `vswhere.exe` 定位 `vcvars64.bat`，以 `x86_64-pc-windows-msvc` 和 `-C target-feature=+crt-static` 编译；不依赖 WSL、MinGW 或 Linux。输出：

```text
gui\src\IpodGui\backend\win-x64\ipodkit-*.exe
gui\dist\iPod Nano Manager\iPod Nano 6 Manager.exe
release\iPod-Nano-6-Manager-1.3.0-win-x64\
release\iPod-Nano-6-Manager-1.3.0-win-x64.zip
```

只重编 GUI 时可省略 `-BuildBackend` 并复用已有原生后端。

## 命令行

发布包的 `ipodkit` 目录包含：

```text
ipodkit-info.exe       只读设备/曲库摘要与签名
ipodkit-list.exe       列出曲目
ipodkit-add.exe        原子批次添加 MP3/M4A
ipodkit-remove.exe     删除曲目
ipodkit-clear.exe      清空曲库
ipodkit-check.exe      只读检查或显式 --repair
ipodkit-edit.exe       查看/编辑曲目字段
ipodkit-playlist.exe   播放列表与智能播放列表
ipodkit-volume.exe     Windows 安全弹出/重新挂载
```

写真实设备时要加 `--device`，例如：

```powershell
.\ipodkit\ipodkit-info.exe F:\
.\ipodkit\ipodkit-add.exe --device F:\ "C:\Music\song.m4a"
.\ipodkit\ipodkit-check.exe --device F:\
.\ipodkit\ipodkit-volume.exe eject F:
```

完整参数与示例见 [`gui/IPODKIT_CLI_ZH.md`](gui/IPODKIT_CLI_ZH.md)。

## 已知限制与验证范围

- 只支持 Windows x64 和 iPod nano 6 正常 USB 模式，不刷写固件，不支持恢复/DFU。
- 未捆绑 Apple 专有驱动。管理器通过 Windows inbox USBSTOR 完成所有曲库操作，不依赖 Apple 服务，也不启动 iTunes。
- 上游 libgpod 对 nano 6 压缩数据库的写入不可靠；本项目直接维护 `iTunesCDB`、SQLite 和 HashAB。
- 原生 MSVC 构建、后端启动、SetupAPI 枚举、诊断报告和打包在本开发机验证。开发机未连接实体 iPod，驱动切换/热插拔/真实曲库写入仍需在连接设备的 Windows 10/11 电脑上验收。
- 本仓库及发布包不包含真实 iPod 数据库、曲目、备份或序列号文件。

## 许可证与第三方组件

- 本 fork 的新增修改：MIT + NO CLAUDE License（MITNC-1.0，SPDX：`LicenseRef-MITNC-1.0`），见 [`LICENSE`](LICENSE)。这是 source-available 许可证，不属于 OSI 认可的开源许可证。
- 上游项目 `tinaut1986/ipodkit`：MIT，适用于上游代码与文档，原文见 [`LICENSES/MIT-upstream.txt`](LICENSES/MIT-upstream.txt)
- `third_party/hashab`：来自 `dstaley/hashab`，Unlicense，见 [`third_party/hashab/LICENSE`](third_party/hashab/LICENSE)

完整声明见 [`NOTICE.md`](NOTICE.md)。

## AI 辅助开发署名

- Coding agent：**Codex**
- Model：**Deepseek v4.1 flash 1214**

以上署名按项目维护者要求记录；所有第三方代码仍遵循各自原始许可证。
