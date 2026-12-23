using System.Runtime.InteropServices;
using System.ServiceProcess;

namespace Winhance.Infrastructure.Features.Common.Services;

internal static class RustWindowsQueries
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Row
    {
        internal int Status;
        internal uint State;
    }

    [DllImport("winhance_power.dll", EntryPoint = "winhance_tasks", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern int QueryTasks(string names, uint length, [Out] Row[] results, uint count);

    [DllImport("winhance_power.dll", EntryPoint = "winhance_service", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint QueryService(string name, uint length, out uint state);

    internal static Row[]? Tasks(string[] paths)
    {
        if (paths.Length is 0 or > 4096 || paths.Any(p => string.IsNullOrEmpty(p) || p.Contains('\0'))) return null;
        var packed = string.Join('\0', paths);
        if (packed.Length >= 1048576) return null;
        var rows = new Row[paths.Length];
        try
        {
            return QueryTasks(packed, (uint)packed.Length + 1, rows, (uint)rows.Length) == 0 ? rows : null;
        }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex)) { return null; }
    }

    internal static ServiceControllerStatus? Service(string name)
    {
        if (string.IsNullOrEmpty(name) || name.Contains('\0')) return null;
        try
        {
            return QueryService(name, (uint)name.Length + 1, out var state) == 0
                ? (ServiceControllerStatus)state : null;
        }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex)) { return null; }
    }
}
