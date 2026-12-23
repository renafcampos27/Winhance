using System.Runtime.InteropServices;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Native;

namespace Winhance.Infrastructure.Features.Common.Services;

public sealed class PowerValueOperations : IPowerValueOperations
{
    public uint GetActiveScheme(out Guid scheme)
    {
        if (RustPowerPlanReader.TryReadActiveScheme(out scheme, out var rustStatus))
            return rustStatus;

        scheme = Guid.Empty;
        var result = PowerProf.PowerGetActiveScheme(IntPtr.Zero, out var pointer);
        if (result == 0)
        {
            try { scheme = Marshal.PtrToStructure<Guid>(pointer); }
            finally { PowerProf.LocalFree(pointer); }
        }
        return result;
    }
    [DllImport("winhance_power.dll", EntryPoint = "winhance_value", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    internal static extern uint Value(in Guid scheme, in Guid subgroup, in Guid setting, uint ac, uint write, ref uint value);

    [DllImport("winhance_power.dll", EntryPoint = "winhance_activate", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint ActivatePlan(in Guid scheme);

    public uint Read(Guid scheme, Guid subgroup, Guid setting, bool ac, out uint value)
    {
        value = 0;
        try { return Value(scheme, subgroup, setting, ac ? 1u : 0u, 0, ref value); }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex))
        {
            return ac
                ? PowerProf.PowerReadACValueIndex(IntPtr.Zero, ref scheme, ref subgroup, ref setting, out value)
                : PowerProf.PowerReadDCValueIndex(IntPtr.Zero, ref scheme, ref subgroup, ref setting, out value);
        }
    }

    public uint Write(Guid scheme, Guid subgroup, Guid setting, bool ac, uint value)
    {
        try { return Value(scheme, subgroup, setting, ac ? 1u : 0u, 1, ref value); }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex))
        {
            return ac
                ? PowerProf.PowerWriteACValueIndex(IntPtr.Zero, ref scheme, ref subgroup, ref setting, value)
                : PowerProf.PowerWriteDCValueIndex(IntPtr.Zero, ref scheme, ref subgroup, ref setting, value);
        }
    }

    public uint Activate(Guid scheme)
    {
        try { return ActivatePlan(scheme); }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex))
        {
            return PowerProf.PowerSetActiveScheme(IntPtr.Zero, ref scheme);
        }
    }
}
