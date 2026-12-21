#nullable enable
// Include this file in a .NET 6+ Windows Forms project. Call on the UI thread.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace WinRust
{
    public static class Dialogs
    {
        public sealed record Result(string[] Paths, int FilterIndex);

        // Use the OS dialog before showing UI when custom native controls, a virtual
        // location, a non-extension mask or other unsupported semantics are required.
        public static async Task<Result?> ChooseAsync(
            Form owner, string mode, string title, string directory = "",
            string name = "", string extension = "", string filter = "",
            int index = 1, Func<Result, bool>? accept = null,
            CancellationToken cancellation = default)
        {
            if (owner.IsDisposed || !owner.IsHandleCreated || owner.InvokeRequired)
                throw new InvalidOperationException("Use the active form's UI thread.");
            cancellation.ThrowIfCancellationRequested();
            var masks = filter.Length == 0 ? Array.Empty<string>() : filter.Split('|');
            var fields = new[] {mode, title, directory, name, extension, index.ToString(System.Globalization.CultureInfo.InvariantCulture)}
                .Concat(masks).ToArray();
            if (mode is not ("open" or "save" or "multiple" or "folder") ||
                masks.Length > 32 || masks.Length % 2 != 0 ||
                index < 1 || index > Math.Max(1, masks.Length / 2) ||
                fields.Any(f => f.Any(char.IsControl)))
                throw new ArgumentException("Invalid file dialog options.");
            var utf8 = new UTF8Encoding(false, true);
            var request = utf8.GetBytes(string.Join("\n", fields) + "\n");
            if (request.Length > 65536) throw new ArgumentException("Request too long.");
            var programFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
            if (Environment.Is64BitOperatingSystem)
                programFiles = Environment.GetEnvironmentVariable("ProgramW6432") ??
                    Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
            var exe = Path.Combine(programFiles, "rust-settings", "winrust-dialog-compat.exe");
            if (!Path.IsPathFullyQualified(exe)) throw new FileNotFoundException();
            using var child = new Process { StartInfo = new ProcessStartInfo(exe, "--broker-v1") {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
                RedirectStandardOutput = true, StandardOutputEncoding = utf8
            }};
            var enabled = owner.Enabled;
            using var lifetime = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
            void Closed(object? sender, FormClosedEventArgs e) => lifetime.Cancel();
            void Stop() {
                try { if (!child.HasExited) child.Kill(); }
                catch (InvalidOperationException) { }
                catch (Win32Exception) when (child.HasExited) { }
            }
            owner.FormClosed += Closed;
            try {
                owner.Enabled = false;
                child.Start();
                using var registration = lifetime.Token.Register(Stop);
                var output = child.StandardOutput.ReadToEndAsync();
                await child.StandardInput.BaseStream.WriteAsync(request.AsMemory(), lifetime.Token);
                child.StandardInput.BaseStream.Close();
                await child.WaitForExitAsync(lifetime.Token);
                var response = await output;
                lifetime.Token.ThrowIfCancellationRequested();
                if (child.ExitCode != 0) throw new InvalidOperationException("WinRust dialog failed.");
                if (response == "CANCEL\n") return null;
                var lines = response.Split('\n');
                var header = lines[0].Split(' ');
                if (lines[^1] != "" || header.Length != 3 || header[0] != "OK" ||
                    !int.TryParse(header[1], out int selected) || selected < 1 ||
                    selected > Math.Max(1, masks.Length / 2) ||
                    !int.TryParse(header[2], out int count) || count < 1 ||
                    count > (mode == "multiple" ? 64 : 1) || lines.Length != count + 2)
                    throw new InvalidDataException();
                var paths = lines[1..^1];
                if (paths.Any(p => !Regex.IsMatch(p, @"^[A-Za-z]:\\") || p.Any(char.IsControl)
                    || p.Split('\\').Contains(".."))) throw new InvalidDataException();
                var result = new Result(paths, selected);
                return accept == null || accept(result) ? result : null;
            }
            finally {
                owner.FormClosed -= Closed;
                try { Stop(); }
                finally {
                    if (!owner.IsDisposed) {
                        owner.Enabled = enabled;
                        if (enabled) owner.Activate();
                    }
                }
            }
        }
    }
}
