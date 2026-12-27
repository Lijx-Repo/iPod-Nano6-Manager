using System;
using System.IO;
using System.Text;
using System.Windows.Forms;

namespace IpodNanoManager
{
    internal static class Program
    {
        [STAThread]
        private static int Main(string[] args)
        {
            if (args != null && args.Length > 0 && args[0] == DriverManager.TaskArgument)
            {
                string action = args.Length > 1 ? args[1] : string.Empty;
                string resultPath = null;
                for (int i = 2; i < args.Length - 1; i++)
                {
                    if (args[i] == "--result-b64")
                    {
                        try
                        {
                            resultPath = Encoding.UTF8.GetString(Convert.FromBase64String(args[i + 1]));
                        }
                        catch
                        {
                            resultPath = null;
                        }
                    }
                }
                return DriverManager.RunElevatedTask(action, resultPath);
            }

            if (args != null && args.Length > 0 && args[0] == DriverManager.DiagnosticsArgument)
            {
                string reportPath = args.Length > 1 ? args[1] : Path.Combine(Path.GetTempPath(), "iPodNanoManager-driver.txt");
                return DriverManager.WriteDiagnostics(reportPath, IpodService.FindDevice() != null);
            }

            try
            {
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                BackendManager.Initialize();
                Application.Run(new MainForm());
                return 0;
            }
            catch (Exception ex)
            {
                MessageBox.Show(
                    "程序启动失败：\r\n\r\n" + ex.Message,
                    "iPod nano 6 Manager",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
                return 1;
            }
        }
    }
}
