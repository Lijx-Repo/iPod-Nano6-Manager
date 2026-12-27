using System;
using System.Drawing;
using System.Windows.Forms;

namespace IpodNanoManager
{
    internal sealed class HelpForm : Form
    {
        private readonly ListBox _topicList = new ListBox();
        private readonly Label _topicTitle = new Label();
        private readonly RichTextBox _body = new RichTextBox();
        private readonly Button _copyButton = new Button();
        private readonly HelpTopic[] _topics = BuildTopics();

        private sealed class HelpTopic
        {
            public string Title;
            public string Summary;
            public string Body;
        }

        public HelpForm(int initialTopic)
        {
            Text = "使用帮助 - iPod nano 6 Manager";
            StartPosition = FormStartPosition.CenterParent;
            Size = new Size(900, 660);
            MinimumSize = new Size(760, 560);
            BackColor = Color.FromArgb(244, 246, 250);
            Font = new Font("Microsoft YaHei UI", 9.5f);
            ShowInTaskbar = false;
            MinimizeBox = false;

            var root = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                ColumnCount = 2,
                RowCount = 2,
                Padding = new Padding(14, 14, 14, 10),
                BackColor = BackColor
            };
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, 190));
            root.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 48));

            var navigation = new Panel
            {
                Dock = DockStyle.Fill,
                BackColor = Color.White,
                Margin = new Padding(0, 0, 10, 0),
                Padding = new Padding(10, 12, 10, 12)
            };
            var navigationTitle = new Label
            {
                Text = "帮助主题",
                Dock = DockStyle.Top,
                Height = 30,
                Font = new Font("Microsoft YaHei UI", 10.5f, FontStyle.Bold),
                ForeColor = Color.FromArgb(31, 41, 55)
            };
            _topicList.Dock = DockStyle.Fill;
            _topicList.BorderStyle = BorderStyle.None;
            _topicList.IntegralHeight = false;
            _topicList.ItemHeight = 34;
            _topicList.BackColor = Color.White;
            _topicList.ForeColor = Color.FromArgb(51, 65, 85);
            foreach (HelpTopic topic in _topics) _topicList.Items.Add(topic.Title);
            _topicList.SelectedIndexChanged += delegate { ShowSelectedTopic(); };
            navigation.Controls.Add(_topicList);
            navigation.Controls.Add(navigationTitle);

            var page = new Panel
            {
                Dock = DockStyle.Fill,
                BackColor = Color.White,
                Padding = new Padding(24, 18, 18, 14)
            };
            _topicTitle.Dock = DockStyle.Top;
            _topicTitle.Height = 36;
            _topicTitle.Font = new Font("Microsoft YaHei UI", 16f, FontStyle.Bold);
            _topicTitle.ForeColor = Color.FromArgb(31, 41, 55);
            var summary = new Label
            {
                Name = "summary",
                Dock = DockStyle.Top,
                Height = 42,
                ForeColor = Color.FromArgb(100, 116, 139),
                AutoEllipsis = true
            };
            _body.Dock = DockStyle.Fill;
            _body.BorderStyle = BorderStyle.None;
            _body.ReadOnly = true;
            _body.BackColor = Color.White;
            _body.ForeColor = Color.FromArgb(31, 41, 55);
            _body.Font = new Font("Microsoft YaHei UI", 10f);
            _body.DetectUrls = false;
            _body.WordWrap = true;
            _body.ScrollBars = RichTextBoxScrollBars.Vertical;
            _body.TabStop = false;
            page.Controls.Add(_body);
            page.Controls.Add(summary);
            page.Controls.Add(_topicTitle);

            var buttons = new FlowLayoutPanel
            {
                Dock = DockStyle.Fill,
                FlowDirection = FlowDirection.RightToLeft,
                WrapContents = false,
                Padding = new Padding(0, 10, 0, 0),
                BackColor = BackColor
            };
            var close = new Button { Text = "关闭", Width = 96, Height = 32, DialogResult = DialogResult.OK };
            _copyButton.Text = "复制本页";
            _copyButton.Width = 104;
            _copyButton.Height = 32;
            _copyButton.Margin = new Padding(0, 0, 8, 0);
            _copyButton.Click += delegate { CopyCurrentTopic(); };
            buttons.Controls.Add(close);
            buttons.Controls.Add(_copyButton);

            root.Controls.Add(navigation, 0, 0);
            root.Controls.Add(page, 1, 0);
            root.Controls.Add(buttons, 0, 1);
            root.SetColumnSpan(buttons, 2);
            Controls.Add(root);
            AcceptButton = close;
            CancelButton = close;

            if (initialTopic < 0 || initialTopic >= _topics.Length) initialTopic = 0;
            _topicList.SelectedIndex = initialTopic;
        }

        private void ShowSelectedTopic()
        {
            int index = _topicList.SelectedIndex;
            if (index < 0 || index >= _topics.Length) return;
            HelpTopic topic = _topics[index];
            _copyButton.Text = "复制本页";
            _topicTitle.Text = topic.Title;
            Control[] summary = Controls.Find("summary", true);
            if (summary.Length > 0) ((Label)summary[0]).Text = topic.Summary;
            RenderBody(topic.Body);
        }

        private void RenderBody(string text)
        {
            _body.Clear();
            using (Font heading = new Font(_body.Font, FontStyle.Bold))
            {
                foreach (string raw in text.Replace("\r\n", "\n").Split('\n'))
                {
                    bool isHeading = raw.StartsWith("【", StringComparison.Ordinal);
                    _body.SelectionFont = isHeading ? heading : _body.Font;
                    _body.SelectionColor = isHeading ? Color.FromArgb(30, 64, 175) : Color.FromArgb(31, 41, 55);
                    _body.AppendText(raw + "\n");
                }
            }
            _body.SelectionStart = 0;
            _body.SelectionLength = 0;
            _body.ScrollToCaret();
        }

        private void CopyCurrentTopic()
        {
            int index = _topicList.SelectedIndex;
            if (index < 0) return;
            try
            {
                Clipboard.SetText(_topics[index].Title + "\r\n\r\n" + _topics[index].Body);
                _copyButton.Text = "已复制";
            }
            catch
            {
                _copyButton.Text = "复制失败";
            }
        }

        private static HelpTopic[] BuildTopics()
        {
            return new[]
            {
                new HelpTopic
                {
                    Title = "快速开始",
                    Summary = "连接 iPod nano 6，让程序完成设备与驱动检测，然后导入或管理曲库。",
                    Body = @"【开始之前】
• 使用支持数据传输的 USB 线，普通的仅充电线不会被识别。
• 本程序只管理处于正常播放器模式的 iPod nano 第 6 代，不支持恢复模式、DFU 或其他 iPod 型号。
• 程序已经包含管理器和原生 ipodkit 后端，不需要安装 iTunes、Python 或 WSL。

【连接设备】
1. 保持 iPod 屏幕解锁，用 USB 线连接到电脑。
2. 首次启动时，程序会把自己的原生后端释放到用户本地应用数据目录，随后自动检测设备。
3. 如果 Windows 当前把设备绑定到 AppleIPod 或其他无法显示曲库盘符的驱动，程序会自动请求管理员权限并切换到 Windows 自带的 USBSTOR。
4. 在 UAC 提示中选择“是”，等待状态卡片显示 iPod 型号、盘符、固件、曲目数、容量和签名状态。

【完成一次导入】
• 点击工具栏的“添加音频”，或使用“文件 → 添加音频…”，也可以按 Ctrl+O。
• 选择 MP3 或 M4A 后确认，等待“导入完成”。导入音乐、数据库和 HashAB 签名会在同一批次处理。
• 完成后使用“安全弹出”。看到可以安全拔出的提示后，再断开 USB。

【常用入口】
工具栏保留常用按钮；菜单栏提供同一组操作的完整入口、快捷键、驱动选择和帮助。",
                },
                new HelpTopic
                {
                    Title = "导入与曲目管理",
                    Summary = "添加音频或文件夹、拖放导入、删除所选、清空曲库以及处理封面提示。",
                    Body = @"【支持的内容】
• MP3 音频。
• M4A 容器中的 AAC 和 Apple Lossless（ALAC）。
• 曲名、歌手、专辑等信息来自音频标签。写入前可用标签工具整理元数据。

【添加音乐】
• “添加音频”可选择多个文件。对应菜单：文件 → 添加音频…，快捷键 Ctrl+O。
• “添加文件夹”可导入目录中的音频。对应菜单：文件 → 添加文件夹…，快捷键 Ctrl+Shift+O。
• 勾选“文件夹包含子目录”后将递归扫描。工具栏复选框和“文件”菜单中的同名选项保持同步。
• 可以把音频文件或文件夹直接拖进窗口。拖入目录时同样遵循子目录选项。
• 每次导入会更新音频文件、iTunesCDB、SQLite 曲库以及 Locations.itdb.cbk / iTunesCDB 的 HashAB 签名。失败批次不会提交半成品。

【删除与清空】
• 在曲目列表中点选一行；按住 Ctrl 可多选。
• 点击“删除所选”、工具栏对应按钮、按 Delete，或选择“编辑 → 删除所选曲目”。程序会同时删除数据库记录和音频文件。
• “清空曲库”会要求连续确认两次，而且不会自动提供恢复。执行前请自行保留重要数据的备份。
• 不要直接把文件复制到资源管理器中的 iPod_Control\Music，这样不会把曲目登记进数据库。

【封面提示】
清空曲库后再次导入时，如果出现 ArtworkDB 没有参考图像的提示，表示当前缺少可复用的封面模板。音频和曲库仍可正常导入，只是该次内嵌封面可能被跳过。",
                },
                new HelpTopic
                {
                    Title = "驱动与连接",
                    Summary = "了解 USBSTOR、AppleIPod、自动 UAC 切换、热插拔以及何时可以使用 ipodkit。",
                    Body = @"【管理器需要什么驱动】
• 曲库读写使用 Windows 自带的 USB 大容量存储驱动 USBSTOR，所用 INF 是系统目录中的 usbstor.inf。
• 程序只检查正常 USB 模式下硬件 ID 为 USB\VID_05AC&PID_1266 的父设备。不会改动其他 USB 设备。
• 不包含、不下载也不修改第三方驱动文件。

【程序会自动做什么】
• 程序打开后每约 1.5 秒检查一次插入状态、驱动服务和曲库盘符。
• 检测到目标 iPod 没有绑定 USBSTOR 时，程序自动启动自己的提权任务。Windows 会显示 UAC 确认；同意后调用系统接口为当前设备选择 usbstor.inf。
• 切换后程序等待曲库盘符真正可读。盘符可以是任意字母，程序不假定它一定是 E:。
• 如果切换超时且电脑原本已有 Apple 驱动包，程序会尝试恢复原驱动并在操作日志中说明结果。

【手动操作与 Apple 驱动】
• UAC 被取消后不会对同一次连接反复弹窗。“设备”菜单会显示驱动状态，并提供“切换为 USBSTOR 驱动…”。
• AppleIPod 是 Apple 软件使用的驱动，ipodkit 不能通过它访问曲库。
• 只有目标电脑本来已经安装 Apple 驱动包时，“设备 → 恢复 Apple 驱动…”才可用。恢复后应由 iTunes 或 Apple 软件使用，本管理器无法读取曲库。
• 重新选择 USBSTOR、重新插拔或手动刷新可回到管理状态。",
                },
                new HelpTopic
                {
                    Title = "安全弹出与操作日志",
                    Summary = "如何安全断开设备、阅读日志并判断操作是否真正完成。",
                    Body = @"【安全弹出】
• 导入、删除、清空或诊断完成后再执行弹出。
• 可点击工具栏“安全弹出”、选择“文件 → 安全弹出设备”，或按 Ctrl+E。
• 程序通过 Windows 卷弹出接口请求卸载设备。看到“可以安全拔出”后，再断开 USB 线。
• 不要在写入过程中直接拔出、让电脑休眠或强制结束程序。

【操作日志】
• 窗口下方的日志区按时间记录导入、删除、诊断、弹出及驱动切换结果。
• 日志可选择并复制。发生错误时，先保存对应时间的日志，再进行重试。
• 驱动切换的详细报告由 Windows 驱动选择结果、旧/新服务名、是否等待盘符以及失败原因组成。

【需要重启时】
Windows 偶尔会在驱动变更后返回需要重启的结果。程序会明确提示。请先正常退出程序并重启 Windows，再连接 iPod；不要反复强制切换。

【刷新】
按 F5、点击“刷新设备”或选择“视图 → 刷新设备”可重新读取连接状态、驱动和曲库。手动刷新不会修改曲目。",
                },
                new HelpTopic
                {
                    Title = "故障排查",
                    Summary = "按现象检查连接、驱动、曲库签名及常见提示。",
                    Body = @"【一直显示未检测到 iPod】
• 确认 iPod 已开机并解锁，处于正常播放器模式。
• 更换支持数据传输的 USB 线和电脑 USB 端口；仅在充电不代表数据线可用。
• 程序只处理 VID_05AC&PID_1266。其他 Apple 设备、恢复模式或 DFU 模式不会出现。

【检测到设备，但提示需要选择 USBSTOR】
• 确认 UAC；若已取消，打开“设备”菜单，选择“切换为 USBSTOR 驱动…”重试。
• 若显示 USBSTOR 正在加载，等待程序自动刷新。长时间没有盘符时重新插拔，必要时重启 Windows。

【无法使用 Apple 驱动】
“设备 → 恢复 Apple 驱动…”只有在系统驱动仓库中存在已安装的 AppleIPod 包时才会出现。本程序不分发 Apple 专有驱动。

【签名显示异常或诊断发现问题】
• 不要继续执行添加、删除或清空。
• 先打开“视图 → 曲库诊断”并保存日志。检查期间不要强制断电。
• 若怀疑数据重要，应在其他位置保留原始备份，再尝试任何修复。

【目录中没有曲目】
确认当前显示的是目标 iPod 的盘符，并已成功读取签名状态。也可以按 F5 或“视图 → 刷新设备”。",
                },
                new HelpTopic
                {
                    Title = "菜单与快捷键",
                    Summary = "菜单栏和工具栏提供相同的常用操作；每个操作只放在一个菜单中。",
                    Body = @"【文件】
• 添加音频…　Ctrl+O
• 添加文件夹…　Ctrl+Shift+O
• 添加文件夹时包含子目录
• 安全弹出设备　Ctrl+E
• 退出　Ctrl+Q

【编辑】
• 删除所选曲目　Delete
• 清空曲库…

【视图】
• 刷新设备　F5
• 打开设备目录　Ctrl+L
• 曲库诊断　F7

【设备】
• 显示当前驱动状态；该行只用于提示，不能点击。
• 切换为 USBSTOR 驱动…：检测到需要切换时可用。
• 恢复 Apple 驱动…：仅当电脑已经安装 Apple 驱动包且设备当前不是 AppleIPod 时可用。

【窗口】
• 最小化
• 最大化 / 还原
• 关闭窗口　Ctrl+W

【帮助】
• 使用帮助　F1
• 驱动与连接、故障排查：直接打开对应帮助主题。
• 关于 iPod nano 6 Manager：显示版本、运行环境和第三方组件信息。",
                },
            };
        }
    }
}
