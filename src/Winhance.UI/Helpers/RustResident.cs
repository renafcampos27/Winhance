using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using Winhance.Core.Features.Common.Services;

namespace Winhance.UI.Helpers;

internal static class RustResident
{
    private const string WindowClass = "WinhanceRustResidentV1";
    private static string Executable => Path.Combine(AppContext.BaseDirectory, "winhance_resident.exe");

    internal static async Task<bool> StartAsync(bool background, bool logon, bool resumeConfirmation = false)
    {
        try
        {
            if (FindWindow(WindowClass, null) != IntPtr.Zero)
                return background && IsOurProcessRunning();
            if (!File.Exists(Executable) || (logon && !ResidentStartup.IsProtectedInstallPath(Executable)))
                return false;

            var start = new ProcessStartInfo(Executable)
            {
                WorkingDirectory = AppContext.BaseDirectory,
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardInput = true
            };
            if (background)
                start.ArgumentList.Add(logon ? "--logon" : "--background");
            else
            {
                start.ArgumentList.Add("--handover");
                start.ArgumentList.Add(Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture));
                start.ArgumentList.Add(resumeConfirmation ? "1" : "0");
            }

            using var child = Process.Start(start);
            if (child is null) return false;
            using var input = child.StandardInput;
            var response = await child.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(5));
            if (response != "READY") return false;
            await input.WriteLineAsync("GO");
            await input.FlushAsync();
            return true;
        }
        catch (Exception ex)
        {
            StartupLogger.Log("RustResident", $"Could not start native resident: {ex}");
            return false;
        }
    }

    internal static bool Stop(out bool wasRunning)
    {
        wasRunning = false;
        var window = FindWindow(WindowClass, null);
        if (window == IntPtr.Zero) return true;
        try
        {
            using var process = GetProcess(window);
            if (process is null) return false;
            wasRunning = true;
            // The resident completes any active save before exiting.
            if (!PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero) && !process.HasExited) return false;
            return process.WaitForExit(20000);
        }
        catch (ArgumentException) { return FindWindow(WindowClass, null) == IntPtr.Zero; }
        catch (Exception ex)
        {
            StartupLogger.Log("RustResident", $"Could not stop native resident: {ex}");
            return false;
        }
    }

    private static bool IsOurProcessRunning()
    {
        using var process = GetProcess(FindWindow(WindowClass, null));
        return process is not null && !process.HasExited;
    }

    private static Process? GetProcess(IntPtr window)
    {
        if (GetWindowThreadProcessId(window, out var processId) == 0) return null;
        var process = Process.GetProcessById((int)processId);
        try
        {
            if (string.Equals(process.MainModule?.FileName, Executable, StringComparison.OrdinalIgnoreCase))
                return process;
        }
        catch
        {
            process.Dispose();
            throw;
        }
        process.Dispose();
        return null;
    }

    [DllImport("user32.dll", EntryPoint = "FindWindowW", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string className, string? windowName);
    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
