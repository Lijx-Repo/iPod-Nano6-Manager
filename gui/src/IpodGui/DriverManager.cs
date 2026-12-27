using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading;

namespace IpodNanoManager
{
    internal enum IpodDriverState
    {
        Absent,
        Ready,
        UsbStorPending,
        NeedsUsbStor
    }

    internal sealed class DriverStatus
    {
        public IpodDriverState State { get; set; }
        public bool HardwarePresent { get; set; }
        public bool VolumeReady { get; set; }
        public bool UsbStorBound { get; set; }
        public string InstanceId { get; set; }
        public string Service { get; set; }
        public string Description { get; set; }
        public int ProblemCode { get; set; }
        public string UsbStorInfPath { get; set; }
        public string AppleInfPath { get; set; }
        public int ScannedPresentUsbDevices { get; set; }

        public bool AppleDriverAvailable
        {
            get { return !string.IsNullOrEmpty(AppleInfPath); }
        }

        public bool NeedsUsbStor
        {
            get { return State == IpodDriverState.NeedsUsbStor; }
        }

        public string ProbeKey
        {
            get
            {
                return string.Format(
                    "{0}|{1}|{2}|{3}|{4}",
                    State,
                    InstanceId ?? string.Empty,
                    Service ?? string.Empty,
                    VolumeReady ? "volume" : "novolume",
                    AppleDriverAvailable ? "apple-package" : "no-apple-package");
            }
        }
    }

    /// <summary>
    /// Selects the Windows driver used by an iPod nano 6 (USB VID_05AC PID_1266).
    /// Only Microsoft's inbox USBSTOR driver is used for library access. No Apple
    /// driver files are redistributed; if Apple's package is already installed,
    /// Windows can select it again without downloading anything.
    /// </summary>
    internal static class DriverManager
    {
        public const string TaskArgument = "--driver-task";
        public const string DiagnosticsArgument = "--driver-diagnostics";
        public const string UsbStorAction = "usbstor";
        public const string AppleAction = "apple";

        private const string TargetHardwareId = "USB\\VID_05AC&PID_1266";
        private const uint DigcfPresent = 0x00000002;
        private const uint DigcfAllClasses = 0x00000004;
        private const uint SpdrpDeviceDesc = 0x00000000;
        private const uint SpdrpService = 0x00000004;
        private const uint InstallFlagForce = 0x00000001;
        private const int ErrorNoMoreItems = 259;

        private static readonly object AppleInfGate = new object();
        private static string _cachedAppleInf;
        private static DateTime _appleInfScannedAt = DateTime.MinValue;

        [StructLayout(LayoutKind.Sequential)]
        private struct SpDevinfoData
        {
            public uint Size;
            public Guid ClassGuid;
            public uint DevInst;
            public IntPtr Reserved;
        }

        private sealed class RawDevice
        {
            public string InstanceId;
            public string Service;
            public string Description;
            public int ProblemCode;
        }

        [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "SetupDiGetClassDevsW")]
        private static extern IntPtr SetupDiGetClassDevs(IntPtr classGuid, string enumerator, IntPtr parent, uint flags);

        [DllImport("setupapi.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool SetupDiEnumDeviceInfo(IntPtr deviceInfoSet, uint memberIndex, ref SpDevinfoData deviceInfoData);

        [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "SetupDiGetDeviceInstanceIdW")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool SetupDiGetDeviceInstanceId(
            IntPtr deviceInfoSet,
            ref SpDevinfoData deviceInfoData,
            StringBuilder deviceInstanceId,
            uint deviceInstanceIdSize,
            out uint requiredSize);

        [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "SetupDiGetDeviceRegistryPropertyW")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool SetupDiGetDeviceRegistryProperty(
            IntPtr deviceInfoSet,
            ref SpDevinfoData deviceInfoData,
            uint property,
            out uint propertyRegDataType,
            byte[] propertyBuffer,
            uint propertyBufferSize,
            out uint requiredSize);

        [DllImport("setupapi.dll", SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool SetupDiDestroyDeviceInfoList(IntPtr deviceInfoSet);

        [DllImport("cfgmgr32.dll")]
        private static extern uint CM_Get_DevNode_Status(out uint status, out uint problemNumber, uint devInst, uint flags);

        [DllImport("newdev.dll", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "UpdateDriverForPlugAndPlayDevicesW")]
        [return: MarshalAs(UnmanagedType.Bool)]
        private static extern bool UpdateDriverForPlugAndPlayDevices(
            IntPtr window,
            string hardwareId,
            string fullInfPath,
            uint installFlags,
            [MarshalAs(UnmanagedType.Bool)] out bool rebootRequired);

        public static string ResultPath
        {
            get
            {
                return Path.Combine(
                    Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "iPodNanoManager",
                    "driver-last-result.txt");
            }
        }

        public static DriverStatus Query(bool volumeReady)
        {
            int scanned;
            RawDevice raw = FindPresentNano6(out scanned);
            string usbStorInf = GetUsbStorInfPath();
            string appleInf = FindInstalledAppleInf(false);
            var status = new DriverStatus
            {
                HardwarePresent = raw != null,
                VolumeReady = volumeReady,
                InstanceId = raw == null ? null : raw.InstanceId,
                Service = raw == null ? null : raw.Service,
                Description = raw == null ? null : raw.Description,
                ProblemCode = raw == null ? 0 : raw.ProblemCode,
                UsbStorInfPath = usbStorInf,
                AppleInfPath = appleInf,
                ScannedPresentUsbDevices = scanned,
                UsbStorBound = raw != null && string.Equals(raw.Service, "USBSTOR", StringComparison.OrdinalIgnoreCase)
            };

            if (raw == null)
            {
                status.State = volumeReady ? IpodDriverState.Ready : IpodDriverState.Absent;
            }
            else if (volumeReady)
            {
                status.State = IpodDriverState.Ready;
            }
            else if (status.UsbStorBound)
            {
                status.State = IpodDriverState.UsbStorPending;
            }
            else
            {
                status.State = IpodDriverState.NeedsUsbStor;
            }
            return status;
        }

        private static RawDevice FindPresentNano6(out int scanned)
        {
            scanned = 0;
            IntPtr set = SetupDiGetClassDevs(IntPtr.Zero, "USB", IntPtr.Zero, DigcfPresent | DigcfAllClasses);
            if (set == IntPtr.Zero || set == new IntPtr(-1))
            {
                throw new Win32Exception(Marshal.GetLastWin32Error(), "无法枚举 Windows USB 设备");
            }

            RawDevice selected = null;
            try
            {
                for (uint index = 0; ; index++)
                {
                    var data = new SpDevinfoData();
                    data.Size = (uint)Marshal.SizeOf(typeof(SpDevinfoData));
                    if (!SetupDiEnumDeviceInfo(set, index, ref data))
                    {
                        int error = Marshal.GetLastWin32Error();
                        if (error == ErrorNoMoreItems) break;
                        throw new Win32Exception(error, "枚举 USB 设备信息失败");
                    }

                    scanned++;
                    string instanceId = GetInstanceId(set, ref data);
                    if (!IsNano6ParentInstance(instanceId)) continue;

                    var candidate = new RawDevice
                    {
                        InstanceId = instanceId,
                        Service = GetStringProperty(set, ref data, SpdrpService),
                        Description = GetStringProperty(set, ref data, SpdrpDeviceDesc),
                        ProblemCode = GetProblemCode(data.DevInst)
                    };

                    // Prefer an already working USBSTOR binding if Windows exposes more
                    // than one present node for the same physical device.
                    if (selected == null || string.Equals(candidate.Service, "USBSTOR", StringComparison.OrdinalIgnoreCase))
                    {
                        selected = candidate;
                    }
                }
            }
            finally
            {
                SetupDiDestroyDeviceInfoList(set);
            }
            return selected;
        }

        private static bool IsNano6ParentInstance(string instanceId)
        {
            if (string.IsNullOrEmpty(instanceId)) return false;
            // Match only the parent USB device. Composite Apple interfaces such as
            // USB\\VID_05AC&PID_1266&MI_00 are deliberately ignored.
            return instanceId.StartsWith(TargetHardwareId + "\\", StringComparison.OrdinalIgnoreCase);
        }

        private static string GetInstanceId(IntPtr set, ref SpDevinfoData data)
        {
            var buffer = new StringBuilder(512);
            uint required;
            if (SetupDiGetDeviceInstanceId(set, ref data, buffer, (uint)buffer.Capacity, out required))
            {
                return buffer.ToString();
            }
            return string.Empty;
        }

        private static string GetStringProperty(IntPtr set, ref SpDevinfoData data, uint property)
        {
            var buffer = new byte[2048];
            uint type;
            uint required;
            if (!SetupDiGetDeviceRegistryProperty(set, ref data, property, out type, buffer, (uint)buffer.Length, out required))
            {
                return string.Empty;
            }
            if (required == 0 || required > buffer.Length) return string.Empty;
            string value = Encoding.Unicode.GetString(buffer, 0, (int)required);
            return value.TrimEnd('\0', '\r', '\n');
        }

        private static int GetProblemCode(uint devInst)
        {
            uint status;
            uint problem;
            uint result = CM_Get_DevNode_Status(out status, out problem, devInst, 0);
            return result == 0 ? (int)problem : -1;
        }

        public static string GetUsbStorInfPath()
        {
            string windows = Environment.GetEnvironmentVariable("SystemRoot");
            if (string.IsNullOrEmpty(windows)) windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
            string path = Path.Combine(windows, "INF", "usbstor.inf");
            return File.Exists(path) ? path : null;
        }

        public static string FindInstalledAppleInf(bool forceRefresh)
        {
            lock (AppleInfGate)
            {
                if (!forceRefresh && !string.IsNullOrEmpty(_cachedAppleInf) && File.Exists(_cachedAppleInf))
                {
                    return _cachedAppleInf;
                }
                if (!forceRefresh && (DateTime.UtcNow - _appleInfScannedAt).TotalSeconds < 30)
                {
                    return null;
                }

                _appleInfScannedAt = DateTime.UtcNow;
                _cachedAppleInf = null;
                string windows = Environment.GetEnvironmentVariable("SystemRoot");
                if (string.IsNullOrEmpty(windows)) windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
                string infDirectory = Path.Combine(windows, "INF");
                try
                {
                    DateTime newest = DateTime.MinValue;
                    foreach (string candidate in Directory.GetFiles(infDirectory, "oem*.inf"))
                    {
                        try
                        {
                            var info = new FileInfo(candidate);
                            if (info.Length <= 0 || info.Length > 8 * 1024 * 1024) continue;
                            string text = ReadInfText(candidate);
                            if (text.IndexOf("VID_05AC&PID_1266", StringComparison.OrdinalIgnoreCase) < 0) continue;
                            if (text.IndexOf("AppleIPod", StringComparison.OrdinalIgnoreCase) < 0) continue;
                            if (info.LastWriteTimeUtc >= newest)
                            {
                                newest = info.LastWriteTimeUtc;
                                _cachedAppleInf = candidate;
                            }
                        }
                        catch
                        {
                        }
                    }
                }
                catch
                {
                }
                return _cachedAppleInf;
            }
        }

        private static string ReadInfText(string path)
        {
            byte[] bytes = File.ReadAllBytes(path);
            if (bytes.Length >= 2 && bytes[0] == 0xff && bytes[1] == 0xfe)
            {
                return Encoding.Unicode.GetString(bytes, 2, bytes.Length - 2);
            }
            if (bytes.Length >= 2 && bytes[0] == 0xfe && bytes[1] == 0xff)
            {
                return Encoding.BigEndianUnicode.GetString(bytes, 2, bytes.Length - 2);
            }
            int sample = Math.Min(bytes.Length, 128);
            int zeroOdd = 0;
            for (int i = 1; i < sample; i += 2)
            {
                if (bytes[i] == 0) zeroOdd++;
            }
            if (sample >= 8 && zeroOdd > sample / 4)
            {
                return Encoding.Unicode.GetString(bytes);
            }
            return Encoding.GetEncoding(28591).GetString(bytes);
        }

        public static void InvalidateAppleInfCache()
        {
            lock (AppleInfGate)
            {
                _cachedAppleInf = null;
                _appleInfScannedAt = DateTime.MinValue;
            }
        }

        public static bool IsAdministrator()
        {
            try
            {
                using (WindowsIdentity identity = WindowsIdentity.GetCurrent())
                {
                    var principal = new WindowsPrincipal(identity);
                    return principal.IsInRole(WindowsBuiltInRole.Administrator);
                }
            }
            catch
            {
                return false;
            }
        }

        /// <summary>Starts a UAC-elevated copy of this executable and waits for the driver task.</summary>
        public static int LaunchElevatedTask(string action)
        {
            string resultPath = ResultPath;
            string resultDirectory = Path.GetDirectoryName(resultPath);
            Directory.CreateDirectory(resultDirectory);
            try { File.Delete(resultPath); } catch { }

            string encodedPath = Convert.ToBase64String(Encoding.UTF8.GetBytes(resultPath));
            string executable = Assembly.GetExecutingAssembly().Location;
            var info = new ProcessStartInfo
            {
                FileName = executable,
                Arguments = TaskArgument + " " + action + " --result-b64 " + encodedPath,
                UseShellExecute = true,
                Verb = "runas",
                WindowStyle = ProcessWindowStyle.Hidden
            };
            using (Process process = Process.Start(info))
            {
                if (process == null) return -1;
                process.WaitForExit();
                return process.ExitCode;
            }
        }

        public static string ReadLastResult()
        {
            try
            {
                return File.Exists(ResultPath) ? File.ReadAllText(ResultPath, Encoding.UTF8) : string.Empty;
            }
            catch
            {
                return string.Empty;
            }
        }

        public static int RunElevatedTask(string action, string resultPath)
        {
            if (string.IsNullOrEmpty(resultPath)) resultPath = ResultPath;
            var report = new StringBuilder();
            int exitCode = 1;
            try
            {
                if (!IsAdministrator()) throw new InvalidOperationException("切换驱动需要管理员权限。");
                if (!string.Equals(action, UsbStorAction, StringComparison.OrdinalIgnoreCase) &&
                    !string.Equals(action, AppleAction, StringComparison.OrdinalIgnoreCase))
                {
                    throw new ArgumentException("未知的驱动操作：" + action);
                }

                InvalidateAppleInfCache();
                DriverStatus before = Query(IpodService.FindDevice() != null);
                report.AppendLine("操作: " + action);
                report.AppendLine("之前: " + before.State + "; service=" + (before.Service ?? "(none)") + "; volume=" + before.VolumeReady);
                if (!before.HardwarePresent)
                {
                    throw new InvalidOperationException("未检测到已连接的 iPod nano 6（VID_05AC&PID_1266）。请先连接 iPod 并重试。");
                }

                if (string.Equals(action, UsbStorAction, StringComparison.OrdinalIgnoreCase))
                {
                    exitCode = SelectUsbStor(before, report);
                }
                else
                {
                    exitCode = SelectApple(before, report);
                }
            }
            catch (Exception ex)
            {
                exitCode = 1;
                report.AppendLine("失败: " + ex.Message);
            }

            try
            {
                string directory = Path.GetDirectoryName(resultPath);
                if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);
                File.WriteAllText(resultPath, report.ToString(), new UTF8Encoding(false));
            }
            catch
            {
            }
            return exitCode;
        }

        private static int SelectUsbStor(DriverStatus before, StringBuilder report)
        {
            if (before.VolumeReady && before.State == IpodDriverState.Ready)
            {
                report.AppendLine("结果: 曲库盘符已经可用，无需切换。");
                return 0;
            }

            string inf = before.UsbStorInfPath;
            if (string.IsNullOrEmpty(inf))
            {
                throw new FileNotFoundException("Windows 自带的 INF\\usbstor.inf 不存在，无法安装 USBSTOR 驱动。");
            }

            string appleInf = FindInstalledAppleInf(true);
            bool rebootRequired;
            report.AppendLine("目标: Microsoft USBSTOR (" + inf + ")");
            bool installed = UpdateDriverForPlugAndPlayDevices(IntPtr.Zero, TargetHardwareId, inf, InstallFlagForce, out rebootRequired);
            if (!installed)
            {
                int error = Marshal.GetLastWin32Error();
                throw new Win32Exception(error, "Windows 未能选择 USBSTOR 驱动：" + new Win32Exception(error).Message);
            }
            report.AppendLine("UpdateDriverForPlugAndPlayDevices: 成功; 需要重启=" + rebootRequired);

            DriverStatus after = WaitFor(25, delegate(DriverStatus current)
            {
                // A bound service is not success yet: wait for Windows to finish
                // enumerating the volume so the library is actually readable.
                return current.VolumeReady;
            });
            report.AppendLine("之后: " + after.State + "; service=" + (after.Service ?? "(none)") + "; volume=" + after.VolumeReady);
            if (after.VolumeReady)
            {
                report.AppendLine("结果: USBSTOR 已就绪，iPod 曲库盘符可用。");
                return 0;
            }
            if (rebootRequired)
            {
                report.AppendLine("结果: Windows 已接受 USBSTOR 驱动选择，但要求重启后完成驱动加载。");
                return 3010;
            }

            if (!string.IsNullOrEmpty(appleInf) && after.UsbStorBound)
            {
                report.AppendLine("USBSTOR 未在限定时间内出现盘符，尝试恢复 AppleIPod 驱动…");
                bool rollbackReboot;
                bool restored = UpdateDriverForPlugAndPlayDevices(IntPtr.Zero, TargetHardwareId, appleInf, InstallFlagForce, out rollbackReboot);
                if (restored)
                {
                    WaitFor(15, delegate(DriverStatus current)
                    {
                        return current.HardwarePresent && !current.UsbStorBound;
                    });
                    InvalidateAppleInfCache();
                    throw new InvalidOperationException("USBSTOR 切换后未出现曲库盘符，已自动恢复原来的 AppleIPod 驱动。");
                }
            }
            throw new InvalidOperationException("USBSTOR 已提交，但 25 秒内没有检测到 iPod 曲库盘符。请重新插拔设备后重试；若仍失败，请查看 Windows 设备管理器。");
        }

        private static int SelectApple(DriverStatus before, StringBuilder report)
        {
            string appleInf = FindInstalledAppleInf(true);
            if (string.IsNullOrEmpty(appleInf))
            {
                throw new FileNotFoundException("此电脑没有已安装的 AppleIPod 驱动包，因此无法切换到 Apple 驱动。本程序不分发 Apple 的专有驱动。");
            }
            bool rebootRequired;
            report.AppendLine("目标: AppleIPod (" + appleInf + ")");
            bool installed = UpdateDriverForPlugAndPlayDevices(IntPtr.Zero, TargetHardwareId, appleInf, InstallFlagForce, out rebootRequired);
            if (!installed)
            {
                int error = Marshal.GetLastWin32Error();
                throw new Win32Exception(error, "Windows 未能选择 AppleIPod 驱动：" + new Win32Exception(error).Message);
            }
            report.AppendLine("UpdateDriverForPlugAndPlayDevices: 成功; 需要重启=" + rebootRequired);
            DriverStatus after = WaitFor(25, delegate(DriverStatus current)
            {
                return current.HardwarePresent && string.Equals(current.Service, "AppleIPod", StringComparison.OrdinalIgnoreCase);
            });
            report.AppendLine("之后: " + after.State + "; service=" + (after.Service ?? "(none)"));
            if (string.Equals(after.Service, "AppleIPod", StringComparison.OrdinalIgnoreCase))
            {
                report.AppendLine("结果: 已选择 AppleIPod。此模式供已安装的 iTunes 使用，本管理器无法访问其中的曲库。");
                return rebootRequired ? 3010 : 0;
            }
            if (rebootRequired)
            {
                report.AppendLine("结果: Windows 已接受 AppleIPod 驱动选择，但要求重启后完成驱动加载。");
                return 3010;
            }
            throw new InvalidOperationException("已提交 AppleIPod 驱动，但 25 秒内未确认切换完成。");
        }

        private static DriverStatus WaitFor(int timeoutSeconds, Func<DriverStatus, bool> condition)
        {
            DateTime deadline = DateTime.UtcNow.AddSeconds(timeoutSeconds);
            DriverStatus last = null;
            do
            {
                Thread.Sleep(400);
                try
                {
                    last = Query(IpodService.FindDevice() != null);
                    if (condition(last)) return last;
                }
                catch
                {
                }
            }
            while (DateTime.UtcNow < deadline);
            if (last != null) return last;
            return Query(IpodService.FindDevice() != null);
        }

        public static string FormatDiagnostic(DriverStatus status)
        {
            var text = new StringBuilder();
            text.AppendLine("iPod nano 6 Manager driver diagnostics");
            text.AppendLine("OS: " + Environment.OSVersion);
            text.AppendLine("Process64Bit: " + Environment.Is64BitProcess);
            text.AppendLine("Administrator: " + IsAdministrator());
            text.AppendLine("State: " + status.State);
            text.AppendLine("HardwarePresent: " + status.HardwarePresent);
            text.AppendLine("VolumeReady: " + status.VolumeReady);
            text.AppendLine("UsbStorBound: " + status.UsbStorBound);
            text.AppendLine("InstanceId: " + (status.InstanceId ?? "(none)"));
            text.AppendLine("Service: " + (status.Service ?? "(none)"));
            text.AppendLine("Description: " + (status.Description ?? "(none)"));
            text.AppendLine("ProblemCode: " + status.ProblemCode);
            text.AppendLine("ScannedPresentUsbDevices: " + status.ScannedPresentUsbDevices);
            text.AppendLine("UsbStorInfPath: " + (status.UsbStorInfPath ?? "(missing)"));
            text.AppendLine("AppleInfPath: " + (status.AppleInfPath ?? "(not installed)"));
            text.AppendLine("ResultPath: " + ResultPath);
            return text.ToString();
        }

        public static int WriteDiagnostics(string path, bool volumeReady)
        {
            try
            {
                DriverStatus status = Query(volumeReady);
                File.WriteAllText(path, FormatDiagnostic(status), new UTF8Encoding(false));
                return 0;
            }
            catch (Exception ex)
            {
                try { File.WriteAllText(path, "diagnostics failed: " + ex, new UTF8Encoding(false)); } catch { }
                return 1;
            }
        }
    }
}
