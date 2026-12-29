# Windows 驱动选择说明

## 本程序选择什么驱动

iPod nano 6 在正常 USB 模式下使用硬件 ID `USB\VID_05AC&PID_1266`。要像可移动磁盘一样读写 `iPod_Control`，Windows 需要把该设备绑定到系统自带的 USB Storage 驱动：

```text
%SystemRoot%\INF\usbstor.inf
服务名：USBSTOR
```

Windows 10 和 11 已包含该 INF 与驱动文件，因此发布包没有复制或重新分发 Microsoft 的驱动二进制，也不需要联网下载驱动。

## 自动流程

1. 插入 iPod 后，管理器通过 Windows SetupAPI 枚举当前存在的 USB 设备，只检查父设备实例 `USB\VID_05AC&PID_1266\...`。
2. 如果曲库盘符正常，显示“USBSTOR 已就绪”。
3. 如果检测到目标设备但未绑定 USBSTOR，界面会提示并调用同一程序的提权任务。Windows 显示 UAC，确认后才执行驱动选择。
4. 提权任务调用 Windows `newdev.dll` 的 `UpdateDriverForPlugAndPlayDevicesW`，强制为该硬件 ID 选择 inbox `usbstor.inf`，然后轮询等待可用盘符。
5. 如果绑定后 25 秒内没有出现曲库，而电脑原来装有 AppleIPod 驱动，会尝试恢复原驱动并在日志说明；如果没有可恢复的 Apple 包，会保留错误信息供排错。
6. 成功后，同一设备重新插拔仍使用所选择的驱动。Windows 更新或 Apple 软件以后重新绑定 Apple 驱动时，管理器会再次识别并提示/切换。

驱动切换需要管理员批准，这是 Windows 对驱动安装的安全要求。日常导入、删除、只读诊断不要求以管理员身份运行管理器。

## 手动选择

- 状态卡片或“设备”菜单显示“需要切换为 USBSTOR”时，可从“设备 → 切换为 USBSTOR 驱动…”重试。取消过 UAC 后该操作也保持可用。
- 设备已经通过 USBSTOR 就绪，且注册的 `oem*.inf` 中存在 AppleIPod 包时，“设备”菜单会出现“恢复 Apple 驱动…”。
- 恢复 Apple 后，本管理器将显示需要 USBSTOR 且不能访问曲库；这是给已安装的 Apple/iTunes 软件使用的模式。重新选择 USBSTOR 或重新插拔后，自动流程会再次工作。
- 程序不会卸载 Apple 驱动包，也不会删除曲库数据。只改变当前目标设备的驱动选择。

## 为什么发布包没有 Apple 驱动

Apple 的 `AppleIPod.sys`、目录文件和 INF 是 Apple 的专有组件，不属于本项目的 MITNC-1.0 或上游 MIT 许可内容，也没有被复制进 ZIP。

如果另一台电脑已安装 Apple 的 iPod 支持组件，Windows 驱动仓库里通常会有对应的 `oemNN.inf`。本程序只读取这些系统 INF 来识别是否可恢复，不修改其内容。若电脑从未安装 Apple 驱动，iPad/iPhone 驱动套件也不能代替，本程序只会使用 Windows 的 USBSTOR；这足以完成本管理器所需的全部曲库操作。

## 离线诊断

无需打开窗口即可生成驱动状态报告：

```powershell
& '.\iPod Nano 6 Manager.exe' --driver-diagnostics "$env:TEMP\ipod-driver.txt"
notepad "$env:TEMP\ipod-driver.txt"
```

报告包含进程是否为 64 位/管理员、SetupAPI 扫描到的 USB 设备数量、目标设备是否存在、当前服务名、问题码、`usbstor.inf` 路径，以及是否找到已安装的 Apple INF。没有连接 iPod 时状态应为 `Absent`，扫描数量应大于 0。

## 不能自动处理的情况

- iPod 处于恢复模式或 DFU 模式，或 USB 线只能充电：不会出现目标正常模式硬件 ID。
- 设备管理器报告硬件故障/未知 USB 设备：先换线、换端口，确认设备本身能启动。
- Windows 要求重启：程序会提示。请重启后再连接，不要反复强制安装。
- 企业策略、第三方安全软件或 Windows Update 阻止驱动变更：UAC 后报告会含 Windows 错误码，可将报告交给维护人员。
