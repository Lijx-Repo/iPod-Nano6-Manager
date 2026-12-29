# Windows 原生 ipodkit 命令行工具

本目录中的 9 个 `.exe` 是直接用 Windows 原生 Rust/MSVC 编译的 x86-64 可执行文件，静态链接 C 运行库。复制到另一台 Windows 10/11 x64 电脑即可运行，不需要 WSL、Cygwin、MSYS2、Python、iTunes 或 Rust。

命令行与管理器使用同一份 fork 后的 ipodkit，支持 nano 6 的压缩 `iTunesCDB`、SQLite 曲库及 HashAB 签名。图形界面适合日常导入、删除和诊断；命令行适合批处理和只读检查。

## 前提

- iPod nano 6 已由管理器的 USBSTOR 驱动选择功能挂载为普通盘符。下面以 `F:\` 为例，请换成资源管理器实际显示的字母。
- 先退出管理器和其他会写曲库的程序。读写期间不要拔出设备。
- 写操作会更新签名；重要设备请先备份 `iPod_Control\iTunes`。
- 在 PowerShell 中可用 `& .\ipodkit-info.exe F:\` 的调用形式，路径带空格时要加引号。

## 命令

```text
ipodkit-info.exe <iPod 根目录>
ipodkit-list.exe <iPod 根目录>
ipodkit-add.exe [--device] [--title <text>] [--cover <image>] [--kind music|audiobook|podcast] <根目录> <音频文件>...
ipodkit-remove.exe [--device] <根目录> <曲目 ID 或标题>...
ipodkit-clear.exe [--device] <根目录>
ipodkit-check.exe [--device] <根目录> [--repair] [--orphans delete|adopt] [--remove-missing]
ipodkit-edit.exe [--device] <根目录> <曲目> [字段修改参数]
ipodkit-playlist.exe [--device] <根目录> lists|show|create|rename|delete|add|remove|smart|rules|refresh ...
ipodkit-volume.exe eject|mount <盘符>
```

直接对真实设备的盘符根目录执行写入或修复命令时，要显式加 `--device`；这是程序防止误写整盘的保护。`ipodkit-info`、`ipodkit-list` 和默认模式下的 `ipodkit-check` 是只读的。

## 示例

只读查看设备、固件、曲目数和签名：

```powershell
.\ipodkit-info.exe F:\
```

列出完整曲目（GUI 使用同一输出格式）：

```powershell
.\ipodkit-list.exe F:\
```

一次原子批次导入一个或多个 MP3/M4A：

```powershell
.\ipodkit-add.exe --device F:\ "C:\Music\song.mp3" "C:\Music\album\track.m4a"
```

只读检查，以及需要时的修复：

```powershell
.\ipodkit-check.exe --device F:\
.\ipodkit-check.exe --device F:\ --repair
```

查看某首曲目的字段或评分（省略修改参数时只显示）：

```powershell
.\ipodkit-edit.exe --device F:\ "Gerudo Valley" --stars 5
```

查看播放列表：

```powershell
.\ipodkit-playlist.exe --device F:\ lists
```

安全弹出：

```powershell
.\ipodkit-volume.exe eject F:
```

## 退出码与安全事项

- 成功通常返回 0，失败返回非 0，错误说明写到标准错误。脚本应在继续下一步前检查 `$LASTEXITCODE`。
- `ipodkit-remove` 会删除音频文件和曲库记录；`ipodkit-clear` 会清空曲库。它们没有交互确认，批处理中务必先核对盘符和曲目 ID。
- 标题匹配多首曲目时，删除命令不会改任何一首，而是列出候选 ID；使用 `ipodkit-list` 取得准确 ID。
- 写入结束看到签名有效提示后再弹出或拔出。不要直接复制文件到 `iPod_Control\Music` 来代替导入。
- 本发布物包含 9 个日常/高级命令；上游的 `cover`、`rewrite` 和模板导出实验工具未纳入此目录。

许可证见同目录的 `LICENSE.txt`、`NOTICE.md` 与 `licenses` 文件夹。
