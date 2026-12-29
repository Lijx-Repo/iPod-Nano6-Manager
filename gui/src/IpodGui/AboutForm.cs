using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Text;
using System.Windows.Forms;

namespace IpodNanoManager
{
    internal sealed class AboutForm : Form
    {
        private const string ProjectUrl = "https://github.com/Lijx-Repo/iPod-Nano6-Manager";
        private readonly string _version;

        public AboutForm()
        {
            Assembly assembly = Assembly.GetExecutingAssembly();
            _version = assembly.GetName().Version.ToString();

            Text = "关于 iPod nano 6 Manager";
            StartPosition = FormStartPosition.CenterParent;
            Size = new Size(650, 570);
            MinimumSize = new Size(600, 520);
            BackColor = Color.FromArgb(244, 246, 250);
            Font = new Font("Microsoft YaHei UI", 9.5f);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false;
            MinimizeBox = false;
            ShowInTaskbar = false;

            var root = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                ColumnCount = 1,
                RowCount = 3,
                Padding = new Padding(16, 14, 16, 10),
                BackColor = BackColor
            };
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 104));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 52));

            var heading = new Panel
            {
                Dock = DockStyle.Fill,
                BackColor = Color.White,
                Padding = new Padding(20, 12, 20, 10),
                Margin = new Padding(0, 0, 0, 10)
            };
            var name = new Label
            {
                Text = "iPod nano 6 Manager",
                Font = new Font("Microsoft YaHei UI", 18f, FontStyle.Bold),
                ForeColor = Color.FromArgb(31, 41, 55),
                AutoSize = true,
                Location = new Point(18, 10)
            };
            var version = new Label
            {
                Text = "版本 " + _version,
                ForeColor = Color.FromArgb(100, 116, 139),
                AutoSize = true,
                Location = new Point(21, 50)
            };
            var description = new Label
            {
                Text = "适用于 Windows 的 iPod nano 第 6 代本地曲库管理工具",
                ForeColor = Color.FromArgb(51, 65, 85),
                AutoSize = true,
                Location = new Point(21, 72)
            };
            heading.Controls.Add(name);
            heading.Controls.Add(version);
            heading.Controls.Add(description);

            var tabs = new TabControl { Dock = DockStyle.Fill, Margin = Padding.Empty };
            var aboutTab = new TabPage("关于本程序") { BackColor = Color.White, Padding = new Padding(10) };
            var aboutText = new RichTextBox
            {
                Dock = DockStyle.Fill,
                ReadOnly = true,
                BorderStyle = BorderStyle.None,
                BackColor = Color.White,
                ForeColor = Color.FromArgb(31, 41, 55),
                Font = new Font("Microsoft YaHei UI", 9.8f),
                Text = BuildAboutText(),
                TabStop = false
            };
            aboutTab.Controls.Add(aboutText);

            var componentsTab = new TabPage("第三方组件") { BackColor = Color.White, Padding = new Padding(10) };
            var componentsText = new RichTextBox
            {
                Dock = DockStyle.Fill,
                ReadOnly = true,
                BorderStyle = BorderStyle.None,
                BackColor = Color.White,
                ForeColor = Color.FromArgb(31, 41, 55),
                Font = new Font("Microsoft YaHei UI", 9.8f),
                Text = BuildThirdPartyText(),
                TabStop = false
            };
            componentsTab.Controls.Add(componentsText);
            tabs.TabPages.Add(aboutTab);
            tabs.TabPages.Add(componentsTab);

            var buttons = new FlowLayoutPanel
            {
                Dock = DockStyle.Fill,
                FlowDirection = FlowDirection.RightToLeft,
                WrapContents = false,
                Padding = new Padding(0, 12, 0, 0),
                BackColor = BackColor
            };
            var close = new Button { Text = "确定", Width = 92, Height = 32, DialogResult = DialogResult.OK };
            var copy = new Button { Text = "复制版本信息", Width = 116, Height = 32, Margin = new Padding(0, 0, 8, 0) };
            copy.Click += delegate { CopyVersionInfo(); };
            var project = new Button { Text = "项目主页", Width = 100, Height = 32, Margin = new Padding(0, 0, 8, 0) };
            project.Click += delegate { OpenProjectPage(); };
            buttons.Controls.Add(close);
            buttons.Controls.Add(copy);
            buttons.Controls.Add(project);

            root.Controls.Add(heading, 0, 0);
            root.Controls.Add(tabs, 0, 1);
            root.Controls.Add(buttons, 0, 2);
            Controls.Add(root);
            AcceptButton = close;
            CancelButton = close;
        }

        private string BuildAboutText()
        {
            string backend = string.IsNullOrEmpty(BackendManager.BackendDirectory)
                ? "未初始化"
                : Path.GetFileName(BackendManager.BackendDirectory);
            var text = new StringBuilder();
            text.AppendLine("iPod nano 6 Manager 是一个本地运行的 Windows 桌面程序，用于读取、检查和管理 iPod nano 第 6 代的音乐曲库。");
            text.AppendLine();
            text.AppendLine("主要功能");
            text.AppendLine("• 显示设备型号、固件、盘符、容量、曲目数量和 HashAB 签名状态。");
            text.AppendLine("• 以原子批次导入 MP3 与 M4A（AAC、Apple Lossless），并同步更新曲库和签名。");
            text.AppendLine("• 删除所选曲目、清空曲库、只读诊断，以及通过 Windows 安全弹出设备。");
            text.AppendLine("• 自动检测 Windows 驱动，在需要时通过 UAC 切换为系统自带的 USBSTOR。");
            text.AppendLine();
            text.AppendLine("版本与运行环境");
            text.AppendLine("程序版本：" + _version);
            text.AppendLine("运行框架：.NET Framework " + Environment.Version);
            text.AppendLine("进程架构：" + (Environment.Is64BitProcess ? "64 位（x64）" : "32 位"));
            text.AppendLine("操作系统：" + Environment.OSVersion.VersionString);
            text.AppendLine("原生后端：" + backend + "（7 个内嵌工具）");
            text.AppendLine("曲库驱动：Windows 自带 USBSTOR");
            text.AppendLine();
            text.AppendLine("本程序与 Apple Inc. 没有关联，也不代表其认可。iPod、iTunes 是 Apple Inc. 的商标。");
            return text.ToString();
        }

        private static string BuildThirdPartyText()
        {
            var text = new StringBuilder();
            text.AppendLine("本程序包含或使用以下开源软件与系统组件。");
            text.AppendLine();
            text.AppendLine("ipodkit（修改版 fork）");
            text.AppendLine("• 用途：iPod nano 6 曲库读取与写入、HashAB 签名和原生命令行工具。");
            text.AppendLine("• 上游：https://github.com/tinaut1986/ipodkit");
            text.AppendLine("• 许可证：fork 修改采用 MIT + NO CLAUDE License（MITNC-1.0）；上游代码保留 MIT License。");
            text.AppendLine();
            text.AppendLine("dstaley/hashab");
            text.AppendLine("• 用途：计算和验证 nano 6 所需的 HashAB 签名。");
            text.AppendLine("• 来源：https://github.com/dstaley/hashab");
            text.AppendLine("• 许可证：The Unlicense。");
            text.AppendLine();
            text.AppendLine("Rust 依赖与工具链");
            text.AppendLine("• 原生后端使用 Rust 和所列第三方 crate 构建，版本锁定在仓库的 Cargo.lock 中。");
            text.AppendLine("• Microsoft Visual C++ 运行库以静态方式链接；发布的可执行文件不要求另装运行库。");
            text.AppendLine();
            text.AppendLine("Microsoft Windows 组件");
            text.AppendLine("• .NET Framework 4.x WinForms 提供图形界面。");
            text.AppendLine("• USBSTOR 是 Windows 自带驱动，发布包没有复制 Microsoft 的驱动二进制。");
            text.AppendLine("• AppleIPod 驱动包由 Apple 提供；本程序不分发或下载该驱动。");
            text.AppendLine();
            text.AppendLine("详细许可证和第三方声明见发布目录中的 LICENSE.txt、NOTICE.md 与 licenses 文件夹。");
            return text.ToString();
        }

        private void CopyVersionInfo()
        {
            string info = "iPod nano 6 Manager " + _version + Environment.NewLine +
                ".NET Framework " + Environment.Version + Environment.NewLine +
                Environment.OSVersion.VersionString + Environment.NewLine + ProjectUrl;
            try
            {
                Clipboard.SetText(info);
            }
            catch
            {
            }
        }

        private void OpenProjectPage()
        {
            try
            {
                Process.Start(new ProcessStartInfo(ProjectUrl) { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                MessageBox.Show(this, "无法打开项目主页：" + ex.Message, "关于", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
        }
    }
}
