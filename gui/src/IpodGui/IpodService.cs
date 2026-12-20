using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading;

namespace IpodNanoManager
{
    internal sealed class DeviceInfo
    {
        public string RootPath { get; set; }
        public string DriveLetter { get; set; }
        public string VolumeLabel { get; set; }
        public string Model { get; set; }
        public string Serial { get; set; }
        public string FireWireGuid { get; set; }
        public string Firmware { get; set; }
        public int TrackCount { get; set; }
        public long TotalBytes { get; set; }
        public long FreeBytes { get; set; }
        public bool CbkValid { get; set; }
        public bool DatabaseValid { get; set; }
    }

    internal sealed class TrackItem
    {
        public string Id { get; set; }
        public string Title { get; set; }
        public string Artist { get; set; }
        public string Album { get; set; }
        public string Duration { get; set; }
    }

    internal static class IpodService
    {
        public static DeviceInfo FindDevice()
        {
            foreach (DriveInfo drive in DriveInfo.GetDrives())
            {
                try
                {
                    if (!drive.IsReady) continue;
                    string root = drive.RootDirectory.FullName;
                    string control = Path.Combine(root, "iPod_Control");
                    if (!Directory.Exists(control)) continue;
                    string identity = Path.Combine(control, "Device", "SysInfoExtended");
                    if (!File.Exists(identity)) continue;
                    return new DeviceInfo
                    {
                        RootPath = root,
                        DriveLetter = drive.Name.TrimEnd('\\'),
                        VolumeLabel = drive.VolumeLabel,
                        TotalBytes = drive.TotalSize,
                        FreeBytes = drive.AvailableFreeSpace
                    };
                }
                catch
                {
                }
            }
            return null;
        }

        public static DeviceInfo QueryInfo(DeviceInfo device)
        {
            DeviceInfo result = device;
            ProcessResult process = ProcessRunner.Run(
                BackendManager.GetBackendPath("info"),
                new[] { result.RootPath },
                null,
                CancellationToken.None);
            if (process.ExitCode != 0)
            {
                throw new InvalidOperationException(ErrorText(process));
            }
            foreach (string raw in process.StandardOutput.Split(new[] { "\r\n", "\n" }, StringSplitOptions.None))
            {
                string line = raw.Trim();
                if (line.StartsWith("Model:")) result.Model = Value(line);
                else if (line.StartsWith("Serial number:")) result.Serial = Value(line);
                else if (line.StartsWith("FireWireGUID:")) result.FireWireGuid = Value(line);
                else if (line.StartsWith("Firmware:")) result.Firmware = Value(line);
                else if (line.StartsWith("Tracks:")) result.TrackCount = ParseInt(Value(line));
                else if (line.StartsWith("Locations.itdb.cbk:")) result.CbkValid = Value(line) == "VALID";
                else if (line.StartsWith("iTunesCDB header:")) result.DatabaseValid = Value(line) == "VALID";
            }
            return result;
        }

        public static List<TrackItem> ListTracks(string root)
        {
            ProcessResult process = ProcessRunner.Run(
                BackendManager.GetBackendPath("list"),
                new[] { root },
                null,
                CancellationToken.None);
            if (process.ExitCode != 0)
            {
                throw new InvalidOperationException(ErrorText(process));
            }

            var tracks = new List<TrackItem>();
            foreach (string line in process.StandardOutput.Split(new[] { "\r\n", "\n" }, StringSplitOptions.RemoveEmptyEntries))
            {
                if (!line.StartsWith("TRACK\t")) continue;
                string[] parts = line.Split(new[] { '\t' }, 6);
                if (parts.Length != 6) continue;
                long milliseconds;
                long.TryParse(parts[5], out milliseconds);
                tracks.Add(new TrackItem
                {
                    Id = parts[1],
                    Title = parts[2],
                    Artist = parts[3],
                    Album = parts[4],
                    Duration = FormatDuration(milliseconds)
                });
            }
            return tracks;
        }

        public static string ErrorText(ProcessResult process)
        {
            string error = (process.StandardError ?? string.Empty).Trim();
            if (error.Length == 0) error = (process.StandardOutput ?? string.Empty).Trim();
            if (error.Length == 0) error = "后端返回错误码 " + process.ExitCode;
            return error;
        }

        private static string Value(string line)
        {
            int index = line.IndexOf(':');
            return index < 0 ? string.Empty : line.Substring(index + 1).Trim();
        }

        private static int ParseInt(string value)
        {
            int result;
            int.TryParse(value, out result);
            return result;
        }

        private static string FormatDuration(long milliseconds)
        {
            TimeSpan time = TimeSpan.FromMilliseconds(Math.Max(0, milliseconds));
            return time.TotalHours >= 1
                ? string.Format("{0}:{1:00}:{2:00}", (int)time.TotalHours, time.Minutes, time.Seconds)
                : string.Format("{0:00}:{1:00}", time.Minutes, time.Seconds);
        }
    }
}
