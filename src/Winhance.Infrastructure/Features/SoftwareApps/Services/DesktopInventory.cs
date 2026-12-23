using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
using System.Runtime.InteropServices;
using Winhance.Infrastructure.Features.Common.Services;
using static Winhance.Infrastructure.Features.SoftwareApps.Services.AppStatusDiscoveryService;

namespace Winhance.Infrastructure.Features.SoftwareApps.Services;

internal static class DesktopInventory
{
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint Visitor(IntPtr key, uint keyLength, IntPtr display, uint displayLength, uint flags);

    [DllImport("winhance_power.dll", EntryPoint = "winhance_desktop_apps", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint Read(SafeRegistryHandle parent, Visitor callback);

    internal static RegistryUninstallInfo? TryRead(RegistryKey parent)
    {
        // Keep output private until the entire root succeeds. Never merge partial native results.
        var data = new RegistryUninstallInfo(new(StringComparer.OrdinalIgnoreCase),
            new(StringComparer.OrdinalIgnoreCase), new(StringComparer.OrdinalIgnoreCase));
        try
        {
            var status = Read(parent.Handle, (key, length, display, count, flags) =>
            {
                try
                {
                    var name = Marshal.PtrToStringUni(key, checked((int)length))!;
                    data.AllKeyNames.Add(name);
                    if (flags == 1) return 0;
                    data.KeyNames.Add(name);
                    if (count == 0) return 0;
                    var text = Marshal.PtrToStringUni(display, checked((int)count))!;
                    if (flags == 2) text = Environment.ExpandEnvironmentVariables(text);
                    if (text.Length != 0) data.DisplayNames.Add(text);
                    return 0;
                }
                catch { return 13; }
            });
            return status == 0 ? data : null;
        }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex)) { return null; }
    }
}
