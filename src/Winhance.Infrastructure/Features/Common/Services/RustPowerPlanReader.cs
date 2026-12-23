using System.Runtime.InteropServices;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

internal static class RustPowerPlanReader
{
    private const string Library = "winhance_power.dll";
    private static volatile bool _unavailable;

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint VisitPlan(IntPtr scheme, IntPtr name, nuint nameLength, uint isActive);

    [DllImport(Library, EntryPoint = "winhance_power_list", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint ReadPlans(VisitPlan callback);

    [DllImport(Library, EntryPoint = "winhance_power_active", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint ReadActiveScheme(out Guid scheme);

    internal static List<PowerPlan>? TryReadPlans()
    {
        if (_unavailable) return null;

        var plans = new List<PowerPlan>();
        try
        {
            var status = ReadPlans((scheme, name, nameLength, isActive) =>
            {
                try
                {
                    plans.Add(new PowerPlan
                    {
                        Guid = Marshal.PtrToStructure<Guid>(scheme).ToString(),
                        Name = nameLength == 0 ? "Unknown Power Plan" : Marshal.PtrToStringUni(name, checked((int)nameLength))!,
                        IsActive = isActive != 0
                    });
                    return 1;
                }
                catch
                {
                    // Stop the enumeration without unwinding through Rust.
                    return 0;
                }
            });
            return status == 0 ? plans : null;
        }
        catch (Exception ex) when (IsModuleUnavailable(ex))
        {
            _unavailable = true;
            return null;
        }
    }

    internal static bool TryReadActiveScheme(out Guid scheme, out uint status)
    {
        scheme = Guid.Empty;
        status = 0;
        if (_unavailable) return false;
        try
        {
            status = ReadActiveScheme(out scheme);
            return true;
        }
        catch (Exception ex) when (IsModuleUnavailable(ex))
        {
            _unavailable = true;
            return false;
        }
    }

    private static bool IsModuleUnavailable(Exception ex) =>
        ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException;
}
