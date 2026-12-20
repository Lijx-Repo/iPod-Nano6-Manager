using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Text;
using System.Threading;

namespace IpodNanoManager
{
    internal sealed class ProcessResult
    {
        public int ExitCode { get; set; }
        public string StandardOutput { get; set; }
        public string StandardError { get; set; }
    }

    internal static class ProcessRunner
    {
        public static ProcessResult Run(
            string executable,
            IEnumerable<string> arguments,
            Action<string> onOutput,
            CancellationToken cancellationToken)
        {
            var info = new ProcessStartInfo
            {
                FileName = executable,
                Arguments = BuildArguments(arguments),
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                StandardOutputEncoding = Encoding.UTF8,
                StandardErrorEncoding = Encoding.UTF8
            };

            var stdout = new StringBuilder();
            var stderr = new StringBuilder();
            var gate = new object();
            using (var process = new Process())
            {
                process.StartInfo = info;
                process.OutputDataReceived += (sender, e) =>
                {
                    if (e.Data == null) return;
                    lock (gate)
                    {
                        stdout.AppendLine(e.Data);
                    }
                    if (onOutput != null) onOutput(e.Data);
                };
                process.ErrorDataReceived += (sender, e) =>
                {
                    if (e.Data == null) return;
                    lock (gate)
                    {
                        stderr.AppendLine(e.Data);
                    }
                    if (onOutput != null) onOutput(e.Data);
                };

                if (!process.Start())
                {
                    throw new InvalidOperationException("无法启动后端：" + executable);
                }
                process.BeginOutputReadLine();
                process.BeginErrorReadLine();

                while (!process.WaitForExit(150))
                {
                    if (cancellationToken.IsCancellationRequested)
                    {
                        try
                        {
                            process.Kill();
                        }
                        catch
                        {
                        }
                        cancellationToken.ThrowIfCancellationRequested();
                    }
                }
                process.WaitForExit();
                lock (gate)
                {
                    return new ProcessResult
                    {
                        ExitCode = process.ExitCode,
                        StandardOutput = stdout.ToString(),
                        StandardError = stderr.ToString()
                    };
                }
            }
        }

        private static string BuildArguments(IEnumerable<string> arguments)
        {
            var parts = new List<string>();
            foreach (string argument in arguments)
            {
                parts.Add(Quote(argument ?? string.Empty));
            }
            return string.Join(" ", parts);
        }

        private static string Quote(string argument)
        {
            if (argument.Length == 0)
            {
                return "\"\"";
            }
            bool needsQuotes = false;
            foreach (char c in argument)
            {
                if (char.IsWhiteSpace(c) || c == '"')
                {
                    needsQuotes = true;
                    break;
                }
            }
            if (!needsQuotes)
            {
                return argument;
            }

            var result = new StringBuilder();
            result.Append('"');
            int backslashes = 0;
            foreach (char c in argument)
            {
                if (c == '\\')
                {
                    backslashes++;
                }
                else if (c == '"')
                {
                    result.Append('\\', backslashes * 2 + 1);
                    result.Append('"');
                    backslashes = 0;
                }
                else
                {
                    result.Append('\\', backslashes);
                    result.Append(c);
                    backslashes = 0;
                }
            }
            result.Append('\\', backslashes * 2);
            result.Append('"');
            return result.ToString();
        }
    }
}
