using System.Runtime.InteropServices;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

public sealed class DisplayRefreshOperations : IDisplayRefreshOperations
{
    private readonly IDisplayModeApi _api;
    public DisplayRefreshOperations() : this(new WindowsDisplayModeApi()) { }
    internal DisplayRefreshOperations(IDisplayModeApi api) => _api = api;
    [DllImport("winhance_power.dll", EntryPoint = "winhance_panel_replacement", ExactSpelling = true,
        CharSet = CharSet.Unicode)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern nuint ReadPanelReplacement(string input, nuint length, [Out] char[] output, nuint capacity);

    public string? ResolveInternalPanel(string savedId)
    {
        if (string.IsNullOrEmpty(savedId) || savedId.Length >= 128) return null;
        try
        {
            var path = new char[128];
            var length = ReadPanelReplacement(savedId, (nuint)savedId.Length, path, (nuint)path.Length);
            return length is > 0 and < 128 ? new string(path, 0, (int)length) : null;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException)
        {
            // Older and managed-only builds retain exact interface matching.
            return null;
        }
    }
    public IReadOnlyList<DisplayRefreshInfo> GetDisplays() => _api.ReadDisplays().Select(d => new DisplayRefreshInfo(
        d.MonitorId, d.Name, (int)d.Current.Width, (int)d.Current.Height, (int)d.Current.Frequency,
        GetAvailableRates(d))).ToArray();
    public IReadOnlyList<DisplayRefreshInfo> GetCurrentDisplays() => _api.ReadCurrentDisplays().Select(d => new DisplayRefreshInfo(
        d.MonitorId, d.Name, (int)d.Current.Width, (int)d.Current.Height, (int)d.Current.Frequency, Array.Empty<int>())).ToArray();

    private int[] GetAvailableRates(DisplayModeState display) => CandidateModes(display)
        .GroupBy(mode => mode.Frequency)
        .Where(group => group.Key == display.Current.Frequency ||
            group.Any(mode => mode.FixedOutput == display.Current.FixedOutput && mode.DisplayFlags == display.Current.DisplayFlags) ||
            _api.Change(display.DeviceName, FrequencyRequest(display.Current, group.Key), testOnly: true) == 0)
        .Select(group => group.Key)
        .Append(display.Current.Frequency)
        .Where(hz => hz > 1)
        .Distinct()
        .Order()
        .Select(hz => (int)hz)
        .ToArray();

    private static IEnumerable<DisplayMode> CandidateModes(DisplayModeState display) =>
        display.Modes.Where(mode => mode.Frequency > 1 && SameDisplayFormat(mode, display.Current));

    private static bool SameDisplayFormat(DisplayMode a, DisplayMode b) => a.Width == b.Width && a.Height == b.Height &&
        a.BitsPerPixel == b.BitsPerPixel && a.Orientation == b.Orientation;

    private static DisplayMode FrequencyRequest(DisplayMode current, uint frequency)
    {
        // Some drivers report different scaling or scan flags in their mode lists.
        // Ask Windows whether only the frequency can change in the current mode.
        current.Fields = 0x00400000; // DM_DISPLAYFREQUENCY
        current.Frequency = frequency;
        return current;
    }

    public OperationResult SetRefreshRate(string monitorId, int hertz)
    {
        var display = _api.ReadDisplays().SingleOrDefault(d => string.Equals(d.MonitorId, monitorId, StringComparison.OrdinalIgnoreCase));
        if (display == null) return OperationResult.Failed("The configured monitor is disconnected or cannot be controlled independently.");
        if (hertz <= 1) return OperationResult.Failed("The refresh rate is not supported at the current resolution.");
        if (display.Current.Frequency == hertz) return OperationResult.Succeeded();
        if (!CandidateModes(display).Any(mode => mode.Frequency == hertz))
            return OperationResult.Failed("The refresh rate is not supported at the current resolution.");
        var requested = FrequencyRequest(display.Current, (uint)hertz);
        var test = _api.Change(display.DeviceName, requested, testOnly: true);
        if (test != 0) return OperationResult.Failed($"Windows rejected the refresh rate test (code {test}).");
        if (!MatchesCurrent(display, display.Current))
            return OperationResult.Failed("The display connection or mode changed during the test.");
        var code = _api.Change(display.DeviceName, requested, testOnly: false);
        if (code == 0 && MatchesCurrent(display, requested)) return OperationResult.Succeeded();
        // Some drivers report success but choose another rate. Restore the complete prior mode and verify it.
        if (FindCurrent(display) == null)
            return OperationResult.Failed("The display disconnected before the new mode could be confirmed.");
        var rollback = _api.Change(display.DeviceName, display.Current, testOnly: false);
        var restored = rollback == 0 && MatchesCurrent(display, display.Current);
        return OperationResult.Failed($"Windows did not confirm {hertz} Hz (code {code}). " +
            (restored ? "The previous display mode was restored." : "The previous display mode could not be confirmed."));
    }
    private DisplayModeState? FindCurrent(DisplayModeState before) =>
        _api.ReadCurrentDisplays().SingleOrDefault(d =>
            string.Equals(d.MonitorId, before.MonitorId, StringComparison.OrdinalIgnoreCase) &&
            string.Equals(d.DeviceName, before.DeviceName, StringComparison.OrdinalIgnoreCase));

    private bool MatchesCurrent(DisplayModeState before, DisplayMode expected)
    {
        var actual = FindCurrent(before);
        return actual != null && actual.Current.Frequency == expected.Frequency && SameDisplayFormat(actual.Current, expected)
            && actual.Current.FixedOutput == expected.FixedOutput && actual.Current.DisplayFlags == expected.DisplayFlags
            && actual.Current.X == expected.X && actual.Current.Y == expected.Y;
    }
}

internal sealed record DisplayModeState(string MonitorId, string DeviceName, string Name, DisplayMode Current, IReadOnlyList<DisplayMode> Modes);
internal interface IDisplayModeApi
{
    IReadOnlyList<DisplayModeState> ReadDisplays();
    IReadOnlyList<DisplayModeState> ReadCurrentDisplays() => ReadDisplays();
    int Change(string deviceName, DisplayMode mode, bool testOnly);
}

[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
internal struct DisplayMode
{
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
    public ushort SpecVersion, DriverVersion, Size, DriverExtra;
    public uint Fields;
    public int X, Y;
    public uint Orientation, FixedOutput;
    public short Color, Duplex, YResolution, TTOption, Collate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
    public ushort LogPixels;
    public uint BitsPerPixel, Width, Height, DisplayFlags, Frequency, IcmMethod, IcmIntent, MediaType, DitherType,
        Reserved1, Reserved2, PanningWidth, PanningHeight;
    public static DisplayMode Create() => new() { Size = (ushort)Marshal.SizeOf<DisplayMode>(), DeviceName = "", FormName = "" };
}

internal sealed class WindowsDisplayModeApi : IDisplayModeApi
{
    public IReadOnlyList<DisplayModeState> ReadDisplays() => ReadDisplays(includeModes: true);
    public IReadOnlyList<DisplayModeState> ReadCurrentDisplays() => ReadDisplays(includeModes: false);
    private static IReadOnlyList<DisplayModeState> ReadDisplays(bool includeModes) =>
        RustEnergyReader.TryDisplays(includeModes) ?? ReadManaged(includeModes);
    internal static IReadOnlyList<DisplayModeState> ReadManaged(bool includeModes)
    {
        var result = new List<DisplayModeState>();
        for (uint index = 0; ; index++)
        {
            var adapter = DisplayDevice.Create();
            if (!EnumDisplayDevices(null, index, ref adapter, 0)) break;
            if ((adapter.StateFlags & 1) == 0 || (adapter.StateFlags & (8 | 0x4000000)) != 0) continue;
            var monitors = new List<DisplayDevice>();
            for (uint child = 0; ; child++)
            {
                var monitor = DisplayDevice.Create();
                if (!EnumDisplayDevices(adapter.DeviceName, child, ref monitor, 1)) break; // interface identity, not DISPLAY1
                if ((monitor.StateFlags & 1) != 0 && !string.IsNullOrWhiteSpace(monitor.DeviceId)) monitors.Add(monitor);
            }
            // Cloned outputs share a GDI source and cannot be controlled as independent monitors here.
            if (monitors.Count != 1) continue;
            var current = DisplayMode.Create();
            if (!EnumDisplaySettings(adapter.DeviceName, -1, ref current)) continue;
            var modes = new List<DisplayMode>();
            for (int modeIndex = 0; includeModes; modeIndex++)
            {
                var mode = DisplayMode.Create();
                if (!EnumDisplaySettings(adapter.DeviceName, modeIndex, ref mode)) break;
                modes.Add(mode);
            }
            result.Add(new(monitors[0].DeviceId, adapter.DeviceName,
                $"{monitors[0].DeviceString} · {index + 1}", current, modes));
        }
        return result;
    }
    [DllImport("winhance_power.dll", EntryPoint = "winhance_display_change", ExactSpelling = true, CharSet = CharSet.Unicode)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    internal static extern int ChangeNative(string device, uint length, in DisplayMode mode, uint size, uint test);

    public int Change(string deviceName, DisplayMode mode, bool testOnly)
    {
        try
        {
            return ChangeNative(deviceName, (uint)deviceName.Length, mode,
                (uint)Marshal.SizeOf<DisplayMode>(), testOnly ? 1u : 0u);
        }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex))
        {
            return ChangeDisplaySettingsEx(deviceName, ref mode, IntPtr.Zero, testOnly ? 2u : 1u, IntPtr.Zero);
        }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct DisplayDevice
    {
        public uint Size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceString;
        public uint StateFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceId;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string DeviceKey;
        public static DisplayDevice Create() => new() { Size = (uint)Marshal.SizeOf<DisplayDevice>(), DeviceName = "", DeviceString = "", DeviceId = "", DeviceKey = "" };
    }
    [DllImport("user32.dll", EntryPoint = "EnumDisplayDevicesW", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)] private static extern bool EnumDisplayDevices(string? device, uint index, ref DisplayDevice output, uint flags);
    [DllImport("user32.dll", EntryPoint = "EnumDisplaySettingsW", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)] private static extern bool EnumDisplaySettings(string device, int mode, ref DisplayMode output);
    [DllImport("user32.dll", EntryPoint = "ChangeDisplaySettingsExW", CharSet = CharSet.Unicode)]
    private static extern int ChangeDisplaySettingsEx(string device, ref DisplayMode mode, IntPtr window, uint flags, IntPtr parameter);
}
