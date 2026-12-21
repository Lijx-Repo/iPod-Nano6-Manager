# iPod Nano 6 Manager — ipodkit fork

原生 Windows GUI 与命令行工具，用于管理 **iPod nano 第 6 代** 的音乐曲库。项目不需要 iTunes、WSL 或 Python 才能运行；WSL 仅用于交叉编译原生 Windows Rust 后端。

本仓库是 [`tinaut1986/ipodkit`](https://github.com/tinaut1986/ipodkit) 的 fork，基于上游提交 `df0bb04ea62678fc3800a1926acd712700461e03`。

## 功能

- 原生 Windows x64 WinForms GUI
- 自动识别 iPod nano 6、固件、容量和 HashAB 状态
- 列出全部曲目
- 添加 MP3 / M4A（AAC、Apple Lossless）文件、文件夹或拖放导入
- 删除所选曲目、原子化清空曲库
- SQLite、iTunesCDB、Locations.itdb.cbk 一致性检查与修复
- HashAB 签名生成和验证
- Windows 安全弹出
- 单文件 GUI 内嵌压缩后的原生后端

## Fork 中的关键修改

1. 用 [`dstaley/hashab`](https://github.com/dstaley/hashab) 的 C 实现替换原先未通过官方向量的签名器；100/100 测试向量通过。
2. 修正 nano 6 HashAB 随机字节恢复逻辑，使既有签名可以重新验证。
3. 支持空曲库导入第一首曲目：内嵌已验证的 nano 6 `mhit`/`mhip`/`mhia`/`mhii` 数值模板。
4. 清空全部曲目后自动修复遗留的悬空播放列表项。
5. 新增 `ipodkit-list`，为 GUI 输出完整曲目列表。
6. 新增原生 WinForms GUI 与 PowerShell 构建脚本。
7. 增加跨平台 HashAB 官方向量测试、空库导入测试所需资源。

## 下载运行

从 GitHub Releases 下载 `iPod Nano 6 Manager.exe`。这是自包含的 .NET Framework 4.x WinForms 程序，首次启动会把内嵌后端解压到：

```text
%LocalAppData%\iPodNanoManager\backend-1.1.1.0
```

运行前请确认：

- Windows 10/11 x64
- iPod 显示为可访问的 `E:`
- 设备已绑定 Microsoft USBSTOR，而不是 AppleIPod
- 不要启动 iTunes

## 从源码构建

在 Windows PowerShell 中：

```powershell
cd gui
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -Clean -BuildBackend
```

`-BuildBackend` 会通过指定的 WSL 发行版构建 Rust 后端，默认是 `archlinux`：

```powershell
.\build.ps1 -Clean -BuildBackend -WslDistribution archlinux
```

交叉编译环境需要：

- Rust stable 与 `x86_64-pc-windows-gnu` target
- `mingw-w64-gcc`
- 可用的 Cargo 网络或清华 TUNA 镜像

如果 `gui\src\IpodGui\backend\win-x64` 已包含原生后端，可省略 `-BuildBackend`。

## 命令行

上游命令行说明保存在 [`docs/UPSTREAM_CLI_README.md`](docs/UPSTREAM_CLI_README.md)。新增和修改的主要命令：

```text
ipodkit-info <root>
ipodkit-list <root>
ipodkit-add [--device] <root> <mp3-or-m4a...>
ipodkit-remove [--device] <root> <id-or-title...>
ipodkit-clear [--device] <root>
ipodkit-check [--device] <root> [--repair]
ipodkit-volume eject <drive>
```

## 已知限制

- 清空曲库后，第一首带内嵌封面的歌曲会自动用内置数值模板初始化 ArtworkDB 与 `.ithmb` 文件。
- 上游 `libgpod` 会为 nano 6 写出未压缩的 `iTunesDB`，不能作为本设备的可靠写入方案；本项目直接维护压缩 `iTunesCDB` 与 SQLite 曲库。
- 本仓库不包含任何真实 iPod 数据库、曲目或设备备份。

## 许可证与第三方组件

- 本项目及其 fork 修改：MIT，见 [`LICENSE`](LICENSE)
- `third_party/hashab`：来自 `dstaley/hashab`，Unlicense
- 上游项目：`tinaut1986/ipodkit`，MIT

完整声明见 [`NOTICE.md`](NOTICE.md)。

## AI 辅助开发署名

- Coding agent：**Codex**
- Model：**Deepseek v4.1 flash 1214**

以上署名按项目维护者要求记录；所有第三方代码仍遵循各自原始许可证。
