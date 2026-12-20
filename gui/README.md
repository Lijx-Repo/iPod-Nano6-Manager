# iPod nano 6 Manager

原生 Windows WinForms 管理程序，不需要 iTunes、WSL 或 Python。程序内已经嵌入编译好的 Windows x64 后端，首次运行会解压到：

```text
%LocalAppData%\iPodNanoManager\backend-1.1.0.0
```

## 启动

运行：

```text
iPod Nano 6 Manager.exe
```

连接 iPod 后等待约 1–2 秒，程序会显示：

- 设备型号、固件、盘符
- 曲目数量、剩余空间
- `Locations.itdb.cbk` 与 `iTunesCDB` 的 HashAB 状态
- 全部曲目列表

## 导入 MP3 / M4A

方法一：

1. 点击“添加音频”。
2. 选择一个或多个 `.mp3` 或 `.m4a` 文件。
3. 确认导入。

方法二：

1. 点击“添加文件夹”。
2. 需要包含子目录时勾选“文件夹包含子目录”。
3. 确认导入。

方法三：

把 MP3、M4A 文件或文件夹直接拖进窗口。

每次导入都会在一个批次中更新音频文件、`iTunesCDB`、SQLite 曲库和两处 HashAB 签名。M4A 可以是 AAC 或 Apple Lossless（ALAC）。看到“导入完成”后再操作设备。

当前设备清空后 ArtworkDB 没有可复用的封面模板，因此可能看到：

```text
ArtworkDB has no reference images
```

这不会阻止音频导入，只是暂时跳过内嵌封面。

## 删除曲目

- 在列表中按住 `Ctrl` 可多选。
- 点击“删除所选”，确认后会删除对应数据库记录和音频文件。
- “清空曲库”会要求连续确认两次。

## 诊断与弹出

- “诊断”只读检查曲库结构、SQLite 一致性和 HashAB 签名。
- “安全弹出”调用 Windows 卷弹出接口。看到完成提示后再拔出 USB。
- “打开目录”在资源管理器中打开 `E:`。

## 注意事项

- 不要启动 iTunes，否则 Windows 可能重新选择 AppleIPod 驱动。
- 不要直接把音频文件拖进 `E:\iPod_Control\Music`；必须通过本程序或已验证的 `ipodkit-add` 导入。
- 导入前建议先在 Mp3tag 等工具中整理 MP3/M4A 标签。
- 批量修改期间不要拔出设备、休眠或强制结束程序。

## 从源码构建

在 PowerShell 中运行：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\build.ps1 -Clean -BuildBackend -WslDistribution archlinux
```

构建脚本使用 Windows 自带的 .NET Framework `csc.exe`，压缩并嵌入 `src\IpodGui\backend\win-x64` 中的原生后端。输出位于：

```text
gui\dist\iPod Nano Manager\iPod Nano 6 Manager.exe
```

`-BuildBackend` 会调用 `build-backend.ps1`，通过 WSL 中的 Rust 与 MinGW 交叉编译后端。MSYS2/MinGW 运行库已经静态链接进后端；最终目录不需要额外 DLL。
