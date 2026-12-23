using System.Runtime.InteropServices;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

internal static class RustEnergyReader
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Request
    {
        internal Guid Subgroup, Setting;
        internal uint Ac, Dc, Valid;
    }

    [DllImport("winhance_power.dll", EntryPoint = "winhance_read_batch", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint ReadBatch(in Guid scheme, [In, Out] Request[] requests, uint count);

    internal static async Task<Dictionary<string, (int? acValue, int? dcValue)>> ReadRequestedAsync(
        this IPowerSettingsQueryService query, IEnumerable<PowerCfgSetting> settings)
    {
        // Alternate implementations retain their own source of truth.
        if (query is PowerSettingsQueryService service)
        {
            var keys = settings.DistinctBy(s => s.SettingGuid, StringComparer.OrdinalIgnoreCase).ToArray();
            if (keys.Length > 0)
            {
                var result = await Task.Run(() => TryRead(service, keys)).ConfigureAwait(false);
                if (result != null) return result;
            }
        }
        return await query.GetAllPowerSettingsACDCAsync().ConfigureAwait(false);
    }

    internal static Dictionary<string, (int?, int?)>? TryRead(PowerSettingsQueryService service, PowerCfgSetting[] keys)
    {
        if (keys.Length is 0 or > 4096) return null;
        var requests = new Request[keys.Length];
        for (int i = 0; i < keys.Length; i++)
            if (!Guid.TryParse(keys[i].SubgroupGuid, out requests[i].Subgroup) ||
                !Guid.TryParse(keys[i].SettingGuid, out requests[i].Setting)) return null;
        try
        {
            var scheme = service.GetActivePowerSchemeGuid();
            if (scheme == Guid.Empty || ReadBatch(in scheme, requests, (uint)requests.Length) != 0 ||
                scheme != service.GetActivePowerSchemeGuid()) return null;
        }
        catch (Exception ex) when (Unavailable(ex)) { return null; }
        var values = new Dictionary<string, (int?, int?)>(StringComparer.OrdinalIgnoreCase);
        for (int i = 0; i < keys.Length; i++)
        {
            var row = requests[i];
            if (row.Valid == 0) continue;
            values[keys[i].SettingGuid] = ((row.Valid & 1) != 0 ? unchecked((int)row.Ac) : null,
                (row.Valid & 2) != 0 ? unchecked((int)row.Dc) : null);
        }
        return values.Count == 0 ? null : values;
    }

    internal static bool Unavailable(Exception ex) =>
        ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException;

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint Visitor(IntPtr id, IntPtr device, IntPtr label, IntPtr current, IntPtr modes, nuint count);

    [DllImport("winhance_power.dll", EntryPoint = "winhance_displays", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint VisitDisplays(uint full, uint modeSize, Visitor visit);

    internal static List<DisplayModeState>? TryDisplays(bool full)
    {
        var screens = new List<DisplayModeState>();
        int size = Marshal.SizeOf<DisplayMode>();
        try
        {
            var status = VisitDisplays(full ? 1u : 0u, (uint)size, (id, device, label, current, modes, count) =>
            {
                try
                {
                    if (count > 4096) return 13;
                    var records = new DisplayMode[(int)count];
                    for (int i = 0; i < records.Length; i++)
                        records[i] = Marshal.PtrToStructure<DisplayMode>(modes + i * size);
                    screens.Add(new(Marshal.PtrToStringUni(id)!, Marshal.PtrToStringUni(device)!,
                        Marshal.PtrToStringUni(label)!, Marshal.PtrToStructure<DisplayMode>(current), records));
                    return 0;
                }
                catch { return 13; } // Never unwind through the native visitor.
            });
            return status == 0 ? screens : null;
        }
        catch (Exception ex) when (Unavailable(ex)) { return null; }
    }
}
