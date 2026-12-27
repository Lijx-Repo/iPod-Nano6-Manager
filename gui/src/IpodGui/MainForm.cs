using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace IpodNanoManager
{
    internal sealed class MainForm : Form
    {
        private readonly List<Button> _actionButtons = new List<Button>();
        private readonly MenuStrip _mainMenu = new MenuStrip();
        private readonly DataGridView _grid = new DataGridView();
        private readonly TextBox _log = new TextBox();
        private readonly CheckBox _recurse = new CheckBox();
        private readonly ProgressBar _progress = new ProgressBar();
        private readonly ToolStripStatusLabel _statusText = new ToolStripStatusLabel("正在启动…");
        private readonly Label _deviceName = new Label();
        private readonly Label _deviceSub = new Label();
        private readonly Label _tracksValue = new Label();
        private readonly Label _storageValue = new Label();
        private readonly Label _signatureValue = new Label();
        private readonly Label _deviceIndicator = new Label();
        private readonly System.Windows.Forms.Timer _deviceTimer = new System.Windows.Forms.Timer();
        private ToolStripMenuItem _menuDriverStatus;
        private ToolStripMenuItem _menuAddAudio;
        private ToolStripMenuItem _menuAddFolder;
        private ToolStripMenuItem _menuRecurse;
        private ToolStripMenuItem _menuDelete;
        private ToolStripMenuItem _menuClear;
        private ToolStripMenuItem _menuEject;
        private ToolStripMenuItem _menuRefresh;
        private ToolStripMenuItem _menuOpenFolder;
        private ToolStripMenuItem _menuDiagnose;
        private ToolStripMenuItem _menuUsbDriver;
        private ToolStripMenuItem _menuAppleDriver;
        private ToolStripMenuItem _menuMaximize;
        private DeviceInfo _device;
        private DriverStatus _driverStatus;
        private string _lastProbeKey = string.Empty;
        private string _autoAttemptedInstance;
        private bool _suppressAutoRefresh;
        private bool _busy;

        public MainForm()
        {
            AutoScaleDimensions = new SizeF(96f, 96f);
            AutoScaleMode = AutoScaleMode.Dpi;
            Text = "iPod nano 6 Manager";
            StartPosition = FormStartPosition.CenterScreen;
            MinimumSize = new Size(1060, 700);
            Size = new Size(1220, 800);
            BackColor = Color.FromArgb(244, 246, 250);
            Font = new Font("Microsoft YaHei UI", 9.5f);
            AllowDrop = true;
            DragEnter += OnDragEnter;
            DragDrop += OnDragDrop;
            Shown += async (sender, args) => await RefreshDeviceAsync(true);
            BuildInterface();
            _deviceTimer.Interval = 1500;
            _deviceTimer.Tick += OnDeviceTimerTick;
            _deviceTimer.Start();
            FormClosed += delegate { _deviceTimer.Stop(); _deviceTimer.Dispose(); };
        }

        private void BuildInterface()
        {
            var root = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                ColumnCount = 1,
                RowCount = 5,
                Margin = Padding.Empty,
                Padding = Padding.Empty
            };
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 112));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 56));
            root.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 142));
            root.RowStyles.Add(new RowStyle(SizeType.Absolute, 28));
            Controls.Add(root);

            root.Controls.Add(BuildStatusCard(), 0, 0);
            root.Controls.Add(BuildToolbar(), 0, 1);
            root.Controls.Add(BuildGrid(), 0, 2);
            root.Controls.Add(BuildLog(), 0, 3);
            root.Controls.Add(BuildStatusStrip(), 0, 4);

            BuildMenu();
            Controls.Add(_mainMenu);
            MainMenuStrip = _mainMenu;
        }

        private void BuildMenu()
        {
            _mainMenu.Dock = DockStyle.Top;
            _mainMenu.AutoSize = true;
            _mainMenu.BackColor = Color.White;
            _mainMenu.ForeColor = Color.FromArgb(31, 41, 55);
            _mainMenu.Padding = new Padding(8, 2, 0, 2);
            _mainMenu.ShowItemToolTips = true;

            var fileMenu = new ToolStripMenuItem("文件(&F)");
            _menuAddAudio = AddMenuItem(fileMenu, "添加音频…", Keys.Control | Keys.O, async delegate { await ChooseFilesAsync(); }, "从电脑选择一个或多个 MP3 / M4A 文件并导入 iPod");
            _menuAddFolder = AddMenuItem(fileMenu, "添加文件夹…", Keys.Control | Keys.Shift | Keys.O, async delegate { await ChooseFolderAsync(); }, "导入文件夹中的 MP3 / M4A 音频");
            _menuRecurse = new ToolStripMenuItem("添加文件夹时包含子目录");
            _menuRecurse.CheckOnClick = true;
            _menuRecurse.Click += delegate { _recurse.Checked = _menuRecurse.Checked; };
            fileMenu.DropDownItems.Add(_menuRecurse);
            fileMenu.DropDownItems.Add(new ToolStripSeparator());
            _menuEject = AddMenuItem(fileMenu, "安全弹出设备", Keys.Control | Keys.E, async delegate { await EjectAsync(); }, "通知 Windows 安全移除 iPod，完成后再拔出 USB");
            fileMenu.DropDownItems.Add(new ToolStripSeparator());
            AddMenuItem(fileMenu, "退出", Keys.Control | Keys.Q, delegate { Close(); }, null);
            _mainMenu.Items.Add(fileMenu);

            var editMenu = new ToolStripMenuItem("编辑(&E)");
            _menuDelete = AddMenuItem(editMenu, "删除所选曲目", Keys.Delete, async delegate { await RemoveSelectedAsync(); }, "删除列表中选中的曲目及其音频文件");
            _menuClear = AddMenuItem(editMenu, "清空曲库…", Keys.None, async delegate { await ClearLibraryAsync(); }, "删除 iPod 中的全部曲目，需要两次确认");
            _mainMenu.Items.Add(editMenu);

            var viewMenu = new ToolStripMenuItem("视图(&V)");
            _menuRefresh = AddMenuItem(viewMenu, "刷新设备", Keys.F5, async delegate { await RefreshDeviceAsync(true); }, "重新检测 iPod、驱动状态和曲库");
            _menuOpenFolder = AddMenuItem(viewMenu, "打开设备目录", Keys.Control | Keys.L, delegate { OpenDeviceFolder(); }, "在文件资源管理器中打开当前 iPod 盘符");
            _menuDiagnose = AddMenuItem(viewMenu, "曲库诊断", Keys.F7, async delegate { await DiagnoseAsync(); }, "只读检查曲库结构、SQLite 一致性和 HashAB 签名");
            _mainMenu.Items.Add(viewMenu);

            var deviceMenu = new ToolStripMenuItem("设备(&D)");
            _menuDriverStatus = new ToolStripMenuItem("驱动：正在检测…");
            _menuDriverStatus.Enabled = false;
            deviceMenu.DropDownItems.Add(_menuDriverStatus);
            deviceMenu.DropDownItems.Add(new ToolStripSeparator());
            _menuUsbDriver = AddMenuItem(deviceMenu, "切换为 USBSTOR 驱动…", Keys.None, async delegate { await SwitchDriverAsync(DriverManager.UsbStorAction, false); }, "请求管理员权限，将 iPod 切换到 Windows 自带的 USBSTOR 驱动");
            _menuAppleDriver = AddMenuItem(deviceMenu, "恢复 Apple 驱动…", Keys.None, async delegate { await SwitchDriverAsync(DriverManager.AppleAction, false); }, "将设备交还给这台电脑已经安装的 AppleIPod 驱动，仅供 iTunes 使用");
            _mainMenu.Items.Add(deviceMenu);

            var windowMenu = new ToolStripMenuItem("窗口(&W)");
            AddMenuItem(windowMenu, "最小化", Keys.None, delegate { WindowState = FormWindowState.Minimized; }, null);
            _menuMaximize = AddMenuItem(windowMenu, "最大化", Keys.None, delegate { ToggleMaximize(); }, null);
            windowMenu.DropDownItems.Add(new ToolStripSeparator());
            AddMenuItem(windowMenu, "关闭窗口", Keys.Control | Keys.W, delegate { Close(); }, null);
            _mainMenu.Items.Add(windowMenu);

            var helpMenu = new ToolStripMenuItem("帮助(&H)");
            AddMenuItem(helpMenu, "使用帮助", Keys.F1, delegate { ShowHelp(0); }, "打开完整使用帮助（F1）");
            AddMenuItem(helpMenu, "驱动与连接", Keys.None, delegate { ShowHelp(2); }, null);
            AddMenuItem(helpMenu, "故障排查", Keys.None, delegate { ShowHelp(4); }, null);
            helpMenu.DropDownItems.Add(new ToolStripSeparator());
            AddMenuItem(helpMenu, "关于 iPod nano 6 Manager", Keys.None, delegate { ShowAbout(); }, null);
            _mainMenu.Items.Add(helpMenu);

            _recurse.CheckedChanged += delegate
            {
                if (_menuRecurse != null) _menuRecurse.Checked = _recurse.Checked;
            };
            Resize += delegate { UpdateWindowMenuText(); };
            UpdateWindowMenuText();
            UpdateMenuState(_device != null);
        }

        private static ToolStripMenuItem AddMenuItem(ToolStripDropDownItem parent, string text, Keys shortcut, EventHandler click, string toolTip)
        {
            var item = new ToolStripMenuItem(text);
            if (shortcut != Keys.None) item.ShortcutKeys = shortcut;
            if (!string.IsNullOrEmpty(toolTip)) item.ToolTipText = toolTip;
            item.Click += click;
            parent.DropDownItems.Add(item);
            return item;
        }

        private void ToggleMaximize()
        {
            WindowState = WindowState == FormWindowState.Maximized ? FormWindowState.Normal : FormWindowState.Maximized;
            UpdateWindowMenuText();
        }

        private void UpdateWindowMenuText()
        {
            if (_menuMaximize != null) _menuMaximize.Text = WindowState == FormWindowState.Maximized ? "还原" : "最大化";
        }

        private void ShowHelp(int topic)
        {
            using (var form = new HelpForm(topic))
            {
                form.ShowDialog(this);
            }
        }

        private void ShowAbout()
        {
            using (var form = new AboutForm())
            {
                form.ShowDialog(this);
            }
        }

        private Control BuildStatusCard()
        {
            var outer = new Panel { Dock = DockStyle.Fill, Padding = new Padding(16, 10, 16, 8), BackColor = BackColor };
            var card = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                BackColor = Color.White,
                ColumnCount = 4,
                RowCount = 1,
                Padding = new Padding(12, 8, 12, 8)
            };
            card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
            card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 17));
            card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 23));
            card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 18));
            outer.Controls.Add(card);

            var devicePanel = new Panel { Dock = DockStyle.Fill };
            _deviceIndicator.Text = "●";
            _deviceIndicator.AutoSize = true;
            _deviceIndicator.Font = new Font("Microsoft YaHei UI", 22f, FontStyle.Bold);
            _deviceIndicator.ForeColor = Color.FromArgb(148, 163, 184);
            _deviceIndicator.Location = new Point(0, 15);
            _deviceName.Text = "正在检测 iPod…";
            _deviceName.AutoSize = true;
            _deviceName.Font = new Font("Microsoft YaHei UI", 13f, FontStyle.Bold);
            _deviceName.ForeColor = Color.FromArgb(31, 41, 55);
            _deviceName.Location = new Point(40, 8);
            _deviceSub.Text = "请连接 iPod nano 6，插入后会自动识别并选择驱动";
            _deviceSub.AutoSize = true;
            _deviceSub.ForeColor = Color.FromArgb(100, 116, 139);
            _deviceSub.Location = new Point(42, 42);
            devicePanel.Controls.Add(_deviceIndicator);
            devicePanel.Controls.Add(_deviceName);
            devicePanel.Controls.Add(_deviceSub);
            card.Controls.Add(devicePanel, 0, 0);
            card.Controls.Add(BuildMetric("曲目", _tracksValue), 1, 0);
            card.Controls.Add(BuildMetric("存储", _storageValue), 2, 0);
            card.Controls.Add(BuildMetric("HashAB 签名", _signatureValue), 3, 0);
            return outer;
        }

        private Control BuildMetric(string caption, Label valueLabel)
        {
            var panel = new Panel { Dock = DockStyle.Fill, Padding = new Padding(8) };
            var captionLabel = new Label
            {
                Text = caption,
                AutoSize = true,
                ForeColor = Color.FromArgb(100, 116, 139),
                Location = new Point(8, 5)
            };
            valueLabel.AutoSize = true;
            valueLabel.Font = new Font("Microsoft YaHei UI", 12f, FontStyle.Bold);
            valueLabel.ForeColor = Color.FromArgb(31, 41, 55);
            valueLabel.Location = new Point(8, 34);
            valueLabel.Text = "—";
            panel.Controls.Add(captionLabel);
            panel.Controls.Add(valueLabel);
            return panel;
        }

        private Control BuildToolbar()
        {
            var flow = new FlowLayoutPanel
            {
                Dock = DockStyle.Fill,
                BackColor = BackColor,
                Padding = new Padding(16, 8, 16, 5),
                WrapContents = false,
                FlowDirection = FlowDirection.LeftToRight
            };
            flow.Controls.Add(MakeButton("刷新设备", 92, async (sender, args) => await RefreshDeviceAsync(true)));
            flow.Controls.Add(MakeButton("添加音频", 106, async (sender, args) => await ChooseFilesAsync()));
            flow.Controls.Add(MakeButton("添加文件夹", 112, async (sender, args) => await ChooseFolderAsync()));
            flow.Controls.Add(MakeButton("删除所选", 100, async (sender, args) => await RemoveSelectedAsync()));
            flow.Controls.Add(MakeButton("清空曲库", 92, async (sender, args) => await ClearLibraryAsync()));
            flow.Controls.Add(MakeButton("安全弹出", 96, async (sender, args) => await EjectAsync()));
            flow.Controls.Add(MakeButton("打开目录", 96, (sender, args) => OpenDeviceFolder()));
            flow.Controls.Add(MakeButton("诊断", 72, async (sender, args) => await DiagnoseAsync()));
            _recurse.Text = "文件夹包含子目录";
            _recurse.AutoSize = true;
            _recurse.Margin = new Padding(10, 8, 0, 0);
            flow.Controls.Add(_recurse);
            return flow;
        }

        private Button MakeButton(string text, int width, EventHandler click)
        {
            var button = new Button
            {
                Text = text,
                Width = width,
                Height = 34,
                FlatStyle = FlatStyle.Flat,
                BackColor = Color.White,
                ForeColor = Color.FromArgb(31, 41, 55),
                Margin = new Padding(0, 0, 8, 0),
                Cursor = Cursors.Hand
            };
            button.FlatAppearance.BorderColor = Color.FromArgb(203, 213, 225);
            button.Click += click;
            _actionButtons.Add(button);
            return button;
        }

        private Control BuildGrid()
        {
            var wrapper = new Panel { Dock = DockStyle.Fill, Padding = new Padding(16, 2, 16, 8), BackColor = BackColor };
            _grid.Dock = DockStyle.Fill;
            _grid.BackgroundColor = Color.White;
            _grid.BorderStyle = BorderStyle.FixedSingle;
            _grid.ReadOnly = true;
            _grid.AllowUserToAddRows = false;
            _grid.AllowUserToDeleteRows = false;
            _grid.AllowUserToResizeRows = false;
            _grid.MultiSelect = true;
            _grid.SelectionMode = DataGridViewSelectionMode.FullRowSelect;
            _grid.RowHeadersVisible = false;
            _grid.AutoGenerateColumns = false;
            _grid.EnableHeadersVisualStyles = false;
            _grid.ColumnHeadersDefaultCellStyle.BackColor = Color.FromArgb(241, 245, 249);
            _grid.ColumnHeadersDefaultCellStyle.ForeColor = Color.FromArgb(51, 65, 85);
            _grid.ColumnHeadersDefaultCellStyle.Font = new Font("Microsoft YaHei UI", 9.5f, FontStyle.Bold);
            _grid.ColumnHeadersHeight = 38;
            _grid.RowTemplate.Height = 34;
            _grid.AlternatingRowsDefaultCellStyle.BackColor = Color.FromArgb(248, 250, 252);
            _grid.AllowDrop = true;
            _grid.DragEnter += OnDragEnter;
            _grid.DragDrop += OnDragDrop;
            AddTextColumn("Id", "ID", 62, false);
            AddTextColumn("Title", "歌名", 310, true);
            AddTextColumn("Artist", "歌手", 190, true);
            AddTextColumn("Album", "专辑", 190, true);
            AddTextColumn("Duration", "时长", 76, false);
            _grid.Columns[0].DefaultCellStyle.Alignment = DataGridViewContentAlignment.MiddleCenter;
            _grid.Columns[4].DefaultCellStyle.Alignment = DataGridViewContentAlignment.MiddleCenter;
            wrapper.Controls.Add(_grid);
            return wrapper;
        }

        private void AddTextColumn(string property, string header, int width, bool fill)
        {
            var column = new DataGridViewTextBoxColumn
            {
                DataPropertyName = property,
                HeaderText = header,
                Width = width,
                SortMode = DataGridViewColumnSortMode.Automatic
            };
            if (fill) column.AutoSizeMode = DataGridViewAutoSizeColumnMode.Fill;
            _grid.Columns.Add(column);
        }

        private Control BuildLog()
        {
            var panel = new TableLayoutPanel
            {
                Dock = DockStyle.Fill,
                BackColor = BackColor,
                ColumnCount = 1,
                RowCount = 2,
                Padding = new Padding(16, 0, 16, 4)
            };
            panel.RowStyles.Add(new RowStyle(SizeType.Absolute, 26));
            panel.RowStyles.Add(new RowStyle(SizeType.Percent, 100));
            var label = new Label
            {
                Text = "操作日志",
                Dock = DockStyle.Fill,
                Font = new Font("Microsoft YaHei UI", 9.5f, FontStyle.Bold),
                ForeColor = Color.FromArgb(51, 65, 85)
            };
            _log.Dock = DockStyle.Fill;
            _log.Multiline = true;
            _log.ReadOnly = true;
            _log.ScrollBars = ScrollBars.Vertical;
            _log.BackColor = Color.FromArgb(15, 23, 42);
            _log.ForeColor = Color.FromArgb(226, 232, 240);
            _log.Font = new Font("Consolas", 9.5f);
            _log.BorderStyle = BorderStyle.FixedSingle;
            panel.Controls.Add(label, 0, 0);
            panel.Controls.Add(_log, 0, 1);
            return panel;
        }

        private Control BuildStatusStrip()
        {
            var strip = new StatusStrip
            {
                Dock = DockStyle.Fill,
                SizingGrip = false,
                BackColor = Color.FromArgb(226, 232, 240)
            };
            _statusText.ForeColor = Color.FromArgb(51, 65, 85);
            strip.Items.Add(_statusText);
            _progress.Style = ProgressBarStyle.Marquee;
            _progress.MarqueeAnimationSpeed = 0;
            _progress.Width = 130;
            _progress.Height = 16;
            _progress.Visible = false;
            var host = new ToolStripControlHost(_progress) { AutoSize = false, Width = 130, Height = 20 };
            strip.Items.Add(host);
            return strip;
        }

        private async Task RefreshDeviceAsync(bool showNoDeviceMessage)
        {
            if (_busy) return;
            if (showNoDeviceMessage)
            {
                _suppressAutoRefresh = false;
            }
            SetBusy(true, "正在检测设备并读取曲库…");
            string autoSwitchInstance = null;
            try
            {
                DeviceQuery query = await Task.Run(() =>
                {
                    DeviceInfo found = IpodService.FindDevice();
                    DriverStatus driver = DriverManager.Query(found != null);
                    if (found == null) return new DeviceQuery { DriverStatus = driver };
                    DeviceInfo info = IpodService.QueryInfo(found);
                    List<TrackItem> tracks = IpodService.ListTracks(found.RootPath);
                    return new DeviceQuery { Device = info, Tracks = tracks, DriverStatus = driver };
                });
                _device = query.Device;
                _driverStatus = query.DriverStatus;
                _lastProbeKey = _driverStatus == null ? string.Empty : _driverStatus.ProbeKey;
                UpdateDriverView(_driverStatus);
                UpdateDeviceView(query.Device, query.Tracks);
                if (_device == null && showNoDeviceMessage)
                {
                    if (_driverStatus != null && _driverStatus.NeedsUsbStor)
                    {
                        AppendLog("检测到 iPod nano 6，但当前驱动无法访问曲库；正在准备切换到 Windows USBSTOR 驱动。");
                    }
                    else if (_driverStatus != null && _driverStatus.State == IpodDriverState.UsbStorPending)
                    {
                        AppendLog("USBSTOR 已绑定，正在等待 Windows 加载 iPod 曲库盘符。");
                    }
                    else
                    {
                        AppendLog("未检测到 iPod nano 6。连接设备后会自动识别；无需手动指定盘符。");
                    }
                }

                if (_driverStatus != null && _driverStatus.NeedsUsbStor &&
                    !string.Equals(_autoAttemptedInstance, _driverStatus.InstanceId, StringComparison.OrdinalIgnoreCase))
                {
                    autoSwitchInstance = _driverStatus.InstanceId;
                }
            }
            catch (Exception ex)
            {
                _device = null;
                UpdateDeviceView(null, null);
                AppendLog("检测失败：" + ex.Message);
                if (showNoDeviceMessage)
                {
                    MessageBox.Show(this, ex.Message, "检测失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
                }
            }
            finally
            {
                SetBusy(false, _device == null ? "未连接 iPod" : "就绪");
            }

            if (autoSwitchInstance != null && !_busy)
            {
                _autoAttemptedInstance = autoSwitchInstance;
                await SwitchDriverAsync(DriverManager.UsbStorAction, true);
            }
        }

        private sealed class DeviceQuery
        {
            public DeviceInfo Device;
            public List<TrackItem> Tracks;
            public DriverStatus DriverStatus;
        }

        private void UpdateDeviceView(DeviceInfo info, List<TrackItem> tracks)
        {
            if (info == null)
            {
                if (_driverStatus != null && _driverStatus.NeedsUsbStor)
                {
                    _deviceIndicator.ForeColor = Color.FromArgb(245, 158, 11);
                    _deviceName.Text = "检测到 iPod，正在选择驱动";
                    _deviceSub.Text = "当前为 " + DriverLabel(_driverStatus) + "；需要 Windows USBSTOR 才能访问曲库";
                }
                else if (_driverStatus != null && _driverStatus.State == IpodDriverState.UsbStorPending)
                {
                    _deviceIndicator.ForeColor = Color.FromArgb(245, 158, 11);
                    _deviceName.Text = "正在加载 iPod 曲库";
                    _deviceSub.Text = "USBSTOR 已就绪，等待 Windows 分配盘符";
                }
                else
                {
                    _deviceIndicator.ForeColor = Color.FromArgb(148, 163, 184);
                    _deviceName.Text = "未检测到 iPod";
                    _deviceSub.Text = "请连接 iPod nano 6，插入后会自动识别并选择驱动";
                }
                _tracksValue.Text = "—";
                _storageValue.Text = "—";
                _signatureValue.Text = "—";
                _signatureValue.ForeColor = Color.FromArgb(31, 41, 55);
                _grid.DataSource = null;
                EnableDeviceActions(false);
                return;
            }

            _deviceIndicator.ForeColor = Color.FromArgb(34, 197, 94);
            _deviceName.Text = info.Model == "iPod nano (6th generation)" ? "iPod nano 6" : (info.Model ?? "iPod nano 6");
            _deviceSub.Text = string.Format("{0}  固件 {1}  SN {2}", info.DriveLetter, info.Firmware, MaskSerial(info.Serial));
            _tracksValue.Text = info.TrackCount.ToString();
            _storageValue.Text = string.Format("{0:N1} GB 可用", info.FreeBytes / 1024d / 1024d / 1024d);
            _signatureValue.Text = info.CbkValid && info.DatabaseValid ? "有效" : "异常";
            _signatureValue.ForeColor = info.CbkValid && info.DatabaseValid
                ? Color.FromArgb(21, 128, 61)
                : Color.FromArgb(185, 28, 28);
            _grid.DataSource = tracks ?? new List<TrackItem>();
            EnableDeviceActions(true);
        }

        private void UpdateDriverView(DriverStatus status)
        {
            _driverStatus = status;
            if (_menuDriverStatus != null)
            {
                if (status == null) _menuDriverStatus.Text = "驱动：正在检测…";
                else if (status.State == IpodDriverState.Ready) _menuDriverStatus.Text = status.UsbStorBound || status.VolumeReady ? "驱动：USBSTOR 已就绪" : "驱动：曲库盘符已就绪";
                else if (status.State == IpodDriverState.UsbStorPending) _menuDriverStatus.Text = "驱动：USBSTOR 正在加载…";
                else if (status.State == IpodDriverState.NeedsUsbStor) _menuDriverStatus.Text = "驱动：需要切换为 USBSTOR";
                else _menuDriverStatus.Text = "驱动：未检测到设备";
            }
            UpdateMenuState(_device != null);
        }

        private static string DriverLabel(DriverStatus status)
        {
            if (status == null || string.IsNullOrEmpty(status.Service)) return "未知驱动";
            return status.Service;
        }

        private async void OnDeviceTimerTick(object sender, EventArgs e)
        {
            if (_busy || IsDisposed) return;
            try
            {
                bool volumeReady = IpodService.FindDevice() != null;
                DriverStatus status = DriverManager.Query(volumeReady);
                UpdateDriverView(status);
                if (_suppressAutoRefresh)
                {
                    // After a safe eject the USB node can remain briefly. Wait until
                    // Windows removes it before watching for the next insertion.
                    if (volumeReady)
                    {
                        _suppressAutoRefresh = false;
                        _autoAttemptedInstance = null;
                    }
                    else
                    {
                        if (!status.HardwarePresent) _autoAttemptedInstance = null;
                        return;
                    }
                }
                if (string.Equals(status.ProbeKey, _lastProbeKey, StringComparison.Ordinal))
                {
                    return;
                }
                if (!status.HardwarePresent && !volumeReady)
                {
                    _autoAttemptedInstance = null;
                }
                await RefreshDeviceAsync(false);
            }
            catch
            {
                // A device can disappear in the middle of enumeration. The next
                // timer tick will observe the settled state.
            }
        }

        private async Task SwitchDriverAsync(string action, bool automatic)
        {
            if (_busy) return;
            bool usbStor = action == DriverManager.UsbStorAction;
            SetBusy(true, usbStor ? "正在请求管理员权限并选择 USBSTOR 驱动…" : "正在请求管理员权限并恢复 Apple 驱动…");
            if (automatic)
            {
                AppendLog("即插即用：检测到 iPod nano 6 需要驱动，正在请求 Windows USBSTOR 切换（请确认 UAC）。");
            }
            else
            {
                AppendLog(usbStor ? "手动切换驱动为 Microsoft USBSTOR。" : "手动切换驱动为已安装的 AppleIPod。");
            }

            int exitCode = -1;
            string launchError = null;
            try
            {
                exitCode = await Task.Run(() => DriverManager.LaunchElevatedTask(action));
                string report = DriverManager.ReadLastResult();
                foreach (string raw in report.Split(new[] { "\r\n", "\n" }, StringSplitOptions.RemoveEmptyEntries))
                {
                    string line = raw.Trim();
                    if (line.Length > 0) AppendLog("驱动：" + line);
                }
            }
            catch (Win32Exception ex)
            {
                if (ex.NativeErrorCode == 1223)
                {
                    launchError = "已取消管理员授权。可从“设备”菜单选择“切换为 USBSTOR 驱动”重试。";
                }
                else
                {
                    launchError = "无法启动驱动切换：" + ex.Message;
                }
            }
            catch (Exception ex)
            {
                launchError = "驱动切换失败：" + ex.Message;
            }
            finally
            {
                DriverManager.InvalidateAppleInfCache();
                if (!usbStor && _driverStatus != null && !string.IsNullOrEmpty(_driverStatus.InstanceId))
                {
                    // A user-selected Apple binding is intentional; do not undo it
                    // automatically until the device is disconnected.
                    _autoAttemptedInstance = _driverStatus.InstanceId;
                }
                SetBusy(false, _device == null ? "未连接 iPod" : "就绪");
            }

            if (launchError != null)
            {
                AppendLog(launchError);
            }
            else if (exitCode == 0)
            {
                AppendLog(usbStor ? "驱动切换完成，USBSTOR 已由 Windows 加载。" : "已恢复 AppleIPod 驱动；仅在 iTunes 中同步时使用此模式。");
                if (usbStor) _autoAttemptedInstance = null;
            }
            else if (exitCode == 3010)
            {
                AppendLog("驱动切换需要重启 Windows 后生效，请重启后再连接 iPod。");
                MessageBox.Show(this, "Windows 要求重启后完成驱动切换。请重启电脑后再连接 iPod。", "需要重启", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            else
            {
                AppendLog("驱动切换未完成（退出码 " + exitCode + "）。请查看上方驱动日志。");
            }
            await RefreshDeviceAsync(false);
        }

        private void EnableDeviceActions(bool connected)
        {
            for (int i = 1; i < _actionButtons.Count; i++)
            {
                _actionButtons[i].Enabled = connected && !_busy;
            }
            _actionButtons[0].Enabled = !_busy;
            UpdateMenuState(connected);
        }

        private void UpdateMenuState(bool connected)
        {
            if (_menuRefresh == null) return;
            bool idle = !_busy;
            bool ready = connected && idle;
            _menuRefresh.Enabled = idle;
            _menuAddAudio.Enabled = ready;
            _menuAddFolder.Enabled = ready;
            _menuRecurse.Enabled = idle;
            _menuDelete.Enabled = ready;
            _menuClear.Enabled = ready;
            _menuEject.Enabled = ready;
            _menuOpenFolder.Enabled = ready;
            _menuDiagnose.Enabled = ready;

            bool needsUsbStor = _driverStatus != null && _driverStatus.NeedsUsbStor;
            _menuUsbDriver.Available = needsUsbStor;
            _menuUsbDriver.Enabled = idle && needsUsbStor;
            bool canRestoreApple = _driverStatus != null && _driverStatus.HardwarePresent && _driverStatus.AppleDriverAvailable &&
                !(_driverStatus.Service != null && string.Equals(_driverStatus.Service, "AppleIPod", StringComparison.OrdinalIgnoreCase));
            _menuAppleDriver.Available = canRestoreApple;
            _menuAppleDriver.Enabled = idle && canRestoreApple;
        }

        private static string MaskSerial(string serial)
        {
            if (string.IsNullOrEmpty(serial)) return "未知";
            if (serial.Length <= 6) return serial;
            return serial.Substring(0, 3) + "…" + serial.Substring(serial.Length - 3);
        }

        private static bool IsSupportedAudioFile(string path)
        {
            string extension = Path.GetExtension(path);
            return string.Equals(extension, ".mp3", StringComparison.OrdinalIgnoreCase) ||
                string.Equals(extension, ".m4a", StringComparison.OrdinalIgnoreCase);
        }

        private static string[] GetSupportedAudioFiles(string folder, SearchOption option)
        {
            return Directory.EnumerateFiles(folder, "*", option)
                .Where(IsSupportedAudioFile)
                .ToArray();
        }

        private async Task ChooseFilesAsync()
        {
            using (var dialog = new OpenFileDialog())
            {
                dialog.Title = "选择要导入 iPod 的音频";
                dialog.Filter =
                    "支持的音频 (*.mp3;*.m4a)|*.mp3;*.m4a|" +
                    "MP3 音频 (*.mp3)|*.mp3|" +
                    "M4A 音频 (*.m4a; AAC / Apple Lossless)|*.m4a";
                dialog.Multiselect = true;
                dialog.CheckFileExists = true;
                if (dialog.ShowDialog(this) == DialogResult.OK)
                {
                    await AddFilesAsync(dialog.FileNames);
                }
            }
        }

        private async Task ChooseFolderAsync()
        {
            using (var dialog = new FolderBrowserDialog())
            {
                dialog.Description = "选择包含 MP3 或 M4A 的文件夹";
                dialog.ShowNewFolderButton = false;
                if (dialog.ShowDialog(this) != DialogResult.OK) return;
                SearchOption option = _recurse.Checked ? SearchOption.AllDirectories : SearchOption.TopDirectoryOnly;
                string[] files;
                try
                {
                    files = GetSupportedAudioFiles(dialog.SelectedPath, option);
                }
                catch (Exception ex)
                {
                    MessageBox.Show(this, ex.Message, "扫描文件夹失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
                    return;
                }
                if (files.Length == 0)
                {
                    MessageBox.Show(this, "所选文件夹中没有 MP3 或 M4A 文件。", "没有音频", MessageBoxButtons.OK, MessageBoxIcon.Information);
                    return;
                }
                await AddFilesAsync(files);
            }
        }

        private async Task AddFilesAsync(IEnumerable<string> paths)
        {
            List<string> files = paths
                .Where(path => File.Exists(path) && IsSupportedAudioFile(path))
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .ToList();
            if (files.Count == 0)
            {
                MessageBox.Show(this, "没有可导入的 MP3 或 M4A 文件。", "导入", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }
            if (_device == null)
            {
                MessageBox.Show(this, "请先连接 iPod。", "未连接", MessageBoxButtons.OK, MessageBoxIcon.Warning);
                return;
            }

            long total = 0;
            foreach (string file in files)
            {
                try { total += new FileInfo(file).Length; } catch { }
            }
            DialogResult answer = MessageBox.Show(
                this,
                string.Format("将向 {0} 导入 {1} 个音频文件（MP3 / M4A），共 {2:N1} MB。\n\n导入过程会更新曲库和 HashAB 签名，是否继续？", _device.DriveLetter, files.Count, total / 1048576d),
                "确认导入",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return;

            SetBusy(true, "正在导入音频…");
            AppendLog(string.Format("开始导入 {0} 个音频文件（MP3 / M4A）。", files.Count));
            try
            {
                foreach (List<string> chunk in ChunkFiles(files))
                {
                    var arguments = new List<string> { "--device", _device.RootPath };
                    arguments.AddRange(chunk);
                    ProcessResult result = await RunBackendAsync("add", arguments, true);
                    if (result.ExitCode != 0)
                    {
                        throw new InvalidOperationException(IpodService.ErrorText(result));
                    }
                }
                AppendLog("导入完成，曲库签名验证通过。");
                MessageBox.Show(this, "音频已成功导入。", "导入完成", MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            catch (Exception ex)
            {
                AppendLog("导入失败：" + ex.Message);
                MessageBox.Show(this, ex.Message, "导入失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            finally
            {
                SetBusy(false, "导入结束");
            }
            await RefreshDeviceAsync(false);
        }

        private static IEnumerable<List<string>> ChunkFiles(List<string> files)
        {
            var chunk = new List<string>();
            int length = 0;
            foreach (string file in files)
            {
                int add = file.Length + 5;
                if (chunk.Count > 0 && length + add > 20000)
                {
                    yield return chunk;
                    chunk = new List<string>();
                    length = 0;
                }
                chunk.Add(file);
                length += add;
            }
            if (chunk.Count > 0) yield return chunk;
        }

        private async Task RemoveSelectedAsync()
        {
            if (_device == null || _grid.SelectedRows.Count == 0)
            {
                MessageBox.Show(this, "请先在列表中选择要删除的曲目。", "删除所选", MessageBoxButtons.OK, MessageBoxIcon.Information);
                return;
            }
            var ids = new List<string>();
            foreach (DataGridViewRow row in _grid.SelectedRows)
            {
                object value = row.Cells[0].Value;
                if (value != null) ids.Add(Convert.ToString(value));
            }
            if (ids.Count == 0) return;
            DialogResult answer = MessageBox.Show(
                this,
                string.Format("确定永久删除选中的 {0} 首曲目及其音频文件吗？", ids.Count),
                "删除所选",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Warning);
            if (answer != DialogResult.Yes) return;

            var arguments = new List<string> { "--device", _device.RootPath };
            arguments.AddRange(ids);
            await ExecuteMutationAsync("remove", arguments, "正在删除所选曲目…", "删除完成");
        }

        private async Task ClearLibraryAsync()
        {
            if (_device == null) return;
            DialogResult first = MessageBox.Show(
                this,
                "这将删除 iPod 内的全部音轨和音频文件，且不会自动恢复。\n\n完整备份位于安装目录的 backups 文件夹时可另行恢复。是否继续？",
                "清空曲库",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Warning,
                MessageBoxDefaultButton.Button2);
            if (first != DialogResult.Yes) return;
            DialogResult second = MessageBox.Show(
                this,
                "最后确认：清空 " + _device.DriveLetter + " 上的整个音乐曲库？",
                "再次确认",
                MessageBoxButtons.OKCancel,
                MessageBoxIcon.Warning,
                MessageBoxDefaultButton.Button2);
            if (second != DialogResult.OK) return;
            await ExecuteMutationAsync(
                "clear",
                new[] { "--device", _device.RootPath },
                "正在清空曲库…",
                "曲库已清空");
        }

        private async Task DiagnoseAsync()
        {
            if (_device == null) return;
            SetBusy(true, "正在诊断曲库和签名…");
            try
            {
                ProcessResult result = await RunBackendAsync("check", new[] { "--device", _device.RootPath }, true);
                AppendLog(result.ExitCode == 0 ? "曲库诊断完成。" : "曲库诊断发现问题：" + IpodService.ErrorText(result));
                MessageBox.Show(
                    this,
                    result.ExitCode == 0 ? "诊断完成，没有发现结构问题。" : "诊断发现异常，请查看日志。",
                    "曲库诊断",
                    MessageBoxButtons.OK,
                    result.ExitCode == 0 ? MessageBoxIcon.Information : MessageBoxIcon.Warning);
            }
            catch (Exception ex)
            {
                AppendLog("诊断失败：" + ex.Message);
                MessageBox.Show(this, ex.Message, "诊断失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            finally
            {
                SetBusy(false, "就绪");
            }
        }

        private async Task ExecuteMutationAsync(string tool, IEnumerable<string> arguments, string busyMessage, string successMessage)
        {
            SetBusy(true, busyMessage);
            try
            {
                ProcessResult result = await RunBackendAsync(tool, arguments, true);
                if (result.ExitCode != 0)
                {
                    throw new InvalidOperationException(IpodService.ErrorText(result));
                }
                AppendLog(successMessage + "，HashAB 签名有效。");
                MessageBox.Show(this, successMessage + "，曲库签名验证通过。", successMessage, MessageBoxButtons.OK, MessageBoxIcon.Information);
            }
            catch (Exception ex)
            {
                AppendLog(successMessage + "失败：" + ex.Message);
                MessageBox.Show(this, ex.Message, "操作失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            finally
            {
                SetBusy(false, "就绪");
            }
            await RefreshDeviceAsync(false);
        }

        private async Task EjectAsync()
        {
            if (_device == null) return;
            string drive = _device.DriveLetter;
            DialogResult answer = MessageBox.Show(
                this,
                "安全弹出 " + drive + "？\n\n弹出后请等待系统提示再拔出 USB。",
                "安全弹出",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Question);
            if (answer != DialogResult.Yes) return;
            SetBusy(true, "正在安全弹出…");
            try
            {
                ProcessResult result = await RunBackendAsync("volume", new[] { "eject", drive }, true);
                if (result.ExitCode != 0) throw new InvalidOperationException(IpodService.ErrorText(result));
                AppendLog("已请求 Windows 安全弹出 " + drive + "。");
                MessageBox.Show(this, "可以安全拔出 iPod 了。", "安全弹出完成", MessageBoxButtons.OK, MessageBoxIcon.Information);
                _device = null;
                _suppressAutoRefresh = true;
                _lastProbeKey = string.Empty;
                UpdateDeviceView(null, null);
            }
            catch (Exception ex)
            {
                AppendLog("弹出失败：" + ex.Message);
                MessageBox.Show(this, ex.Message, "弹出失败", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            finally
            {
                SetBusy(false, _device == null ? "未连接 iPod" : "就绪");
            }
        }

        private void OpenDeviceFolder()
        {
            if (_device == null) return;
            try
            {
                Process.Start(new ProcessStartInfo("explorer.exe", _device.RootPath) { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                AppendLog("打开目录失败：" + ex.Message);
            }
        }

        private async Task<ProcessResult> RunBackendAsync(string tool, IEnumerable<string> arguments, bool logOutput)
        {
            string executable = BackendManager.GetBackendPath(tool);
            var args = arguments.ToList();
            return await Task.Run(() => ProcessRunner.Run(
                executable,
                args,
                logOutput ? line => LogFromWorker(line) : (Action<string>)null,
                CancellationToken.None));
        }

        private void LogFromWorker(string line)
        {
            if (IsDisposed || !IsHandleCreated) return;
            try
            {
                BeginInvoke(new Action(() => AppendLog(line)));
            }
            catch
            {
            }
        }

        private void AppendLog(string message)
        {
            if (string.IsNullOrWhiteSpace(message)) return;
            string entry = "[" + DateTime.Now.ToString("HH:mm:ss") + "] " + message.Trim();
            _log.AppendText(entry + Environment.NewLine);
        }

        private void SetBusy(bool busy, string message)
        {
            _busy = busy;
            _progress.Visible = busy;
            _progress.MarqueeAnimationSpeed = busy ? 30 : 0;
            _statusText.Text = message;
            UseWaitCursor = busy;
            if (busy)
            {
                foreach (Button button in _actionButtons) button.Enabled = false;
                _recurse.Enabled = false;
            }
            else
            {
                _recurse.Enabled = true;
            }
            EnableDeviceActions(_device != null);
        }

        private void OnDragEnter(object sender, DragEventArgs e)
        {
            if (_device == null || _busy)
            {
                e.Effect = DragDropEffects.None;
                return;
            }
            if (e.Data.GetDataPresent(DataFormats.FileDrop))
            {
                object value = e.Data.GetData(DataFormats.FileDrop);
                string[] paths = value as string[];
                if (paths != null && paths.Any(path =>
                    Directory.Exists(path) ||
                    IsSupportedAudioFile(path)))
                {
                    e.Effect = DragDropEffects.Copy;
                    return;
                }
            }
            e.Effect = DragDropEffects.None;
        }

        private async void OnDragDrop(object sender, DragEventArgs e)
        {
            string[] paths = e.Data.GetData(DataFormats.FileDrop) as string[];
            if (paths == null) return;
            var files = new List<string>();
            SearchOption option = _recurse.Checked ? SearchOption.AllDirectories : SearchOption.TopDirectoryOnly;
            foreach (string path in paths)
            {
                try
                {
                    if (Directory.Exists(path))
                    {
                        files.AddRange(GetSupportedAudioFiles(path, option));
                    }
                    else if (File.Exists(path))
                    {
                        files.Add(path);
                    }
                }
                catch (Exception ex)
                {
                    AppendLog("扫描拖入内容失败：" + ex.Message);
                }
            }
            await AddFilesAsync(files);
        }
    }
}
