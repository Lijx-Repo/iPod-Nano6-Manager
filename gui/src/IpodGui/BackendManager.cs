using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;

namespace IpodNanoManager
{
    internal static class BackendManager
    {
        private const string StampHeader = "native-ipodkit-v2";
        private static readonly string[] RequiredTools =
        {
            "add", "info", "list", "clear", "remove", "volume", "check"
        };

        public static string BackendDirectory { get; private set; }

        public static void Initialize()
        {
            string version = Assembly.GetExecutingAssembly().GetName().Version.ToString();
            BackendDirectory = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "iPodNanoManager",
                "backend-" + version);
            Directory.CreateDirectory(BackendDirectory);

            string stampPath = Path.Combine(BackendDirectory, "complete.stamp");
            bool complete = IsCompleteCache(stampPath, version);
            if (complete)
            {
                return;
            }

            Assembly assembly = Assembly.GetExecutingAssembly();
            var stampLines = new string[RequiredTools.Length + 1];
            stampLines[0] = StampHeader + "|" + version;
            int stampIndex = 1;
            foreach (string tool in RequiredTools)
            {
                string resourceName = "backend." + tool + ".gz";
                string destination = GetBackendPath(tool);
                using (Stream resource = assembly.GetManifestResourceStream(resourceName))
                {
                    if (resource == null)
                    {
                        throw new InvalidOperationException("缺少内嵌后端资源：" + resourceName);
                    }
                    string temporary = destination + ".tmp";
                    using (var gzip = new GZipStream(resource, CompressionMode.Decompress))
                    using (var output = new FileStream(temporary, FileMode.Create, FileAccess.Write, FileShare.None))
                    {
                        gzip.CopyTo(output);
                    }
                    if (File.Exists(destination))
                    {
                        File.Delete(destination);
                    }
                    File.Move(temporary, destination);
                }
                stampLines[stampIndex++] = tool + "=" + GetSha256(destination);
            }
            File.WriteAllLines(stampPath, stampLines, new UTF8Encoding(false));
        }

        private static bool IsCompleteCache(string stampPath, string version)
        {
            try
            {
                if (!File.Exists(stampPath)) return false;
                string[] lines = File.ReadAllLines(stampPath, Encoding.UTF8);
                if (lines.Length != RequiredTools.Length + 1 || lines[0] != StampHeader + "|" + version) return false;
                for (int i = 0; i < RequiredTools.Length; i++)
                {
                    string tool = RequiredTools[i];
                    string path = GetBackendPath(tool);
                    if (!File.Exists(path)) return false;
                    string expected = tool + "=" + GetSha256(path);
                    if (!string.Equals(lines[i + 1], expected, StringComparison.OrdinalIgnoreCase)) return false;
                }
                return true;
            }
            catch
            {
                return false;
            }
        }

        private static string GetSha256(string path)
        {
            using (var sha = SHA256.Create())
            using (var stream = File.OpenRead(path))
            {
                return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-", string.Empty).ToLowerInvariant();
            }
        }

        public static string GetBackendPath(string tool)
        {
            return Path.Combine(BackendDirectory, "ipodkit-" + tool + ".exe");
        }
    }
}
