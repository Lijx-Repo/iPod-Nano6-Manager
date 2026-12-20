using System;
using System.IO;
using System.IO.Compression;
using System.Reflection;

namespace IpodNanoManager
{
    internal static class BackendManager
    {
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
            bool complete = File.Exists(stampPath);
            if (complete)
            {
                foreach (string tool in RequiredTools)
                {
                    if (!File.Exists(GetBackendPath(tool)))
                    {
                        complete = false;
                        break;
                    }
                }
            }
            if (complete)
            {
                return;
            }

            Assembly assembly = Assembly.GetExecutingAssembly();
            foreach (string tool in RequiredTools)
            {
                string resourceName = "backend." + tool + ".gz";
                using (Stream resource = assembly.GetManifestResourceStream(resourceName))
                {
                    if (resource == null)
                    {
                        throw new InvalidOperationException("缺少内嵌后端资源：" + resourceName);
                    }
                    string destination = GetBackendPath(tool);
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
            }
            File.WriteAllText(stampPath, version);
        }

        public static string GetBackendPath(string tool)
        {
            return Path.Combine(BackendDirectory, "ipodkit-" + tool + ".exe");
        }
    }
}
