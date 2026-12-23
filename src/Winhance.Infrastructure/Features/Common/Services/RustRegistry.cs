using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
using System.Runtime.InteropServices;

namespace Winhance.Infrastructure.Features.Common.Services;

internal static class RustRegistry
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct Number
    {
        internal ulong Bits;
        internal uint Kind, Status;

        internal object? Box()
        {
            if (Status != 0) return null;
            if (Kind == (uint)RegistryValueKind.DWord) return unchecked((int)Bits);
            return unchecked((long)Bits);
        }
    }

    [DllImport("winhance_power.dll", EntryPoint = "winhance_numbers", ExactSpelling = true, CharSet = CharSet.Unicode)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint ReadNumbers(SafeRegistryHandle key, string names, uint length, [Out] Number[] rows, uint count);

    [DllImport("winhance_power.dll", EntryPoint = "winhance_set_number", ExactSpelling = true, CharSet = CharSet.Unicode)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32)]
    private static extern uint SetNumber(SafeRegistryHandle key, string name, uint length, uint kind, ulong bits);

    internal static Number[]? Read(RegistryKey key, string[] names)
    {
        if (names.Length is 0 or > 4096 || names.Any(n => n.Contains('\0'))) return null;
        var packed = string.Join('\0', names);
        if (packed.Length >= 1048576) return null;
        var rows = new Number[names.Length];
        try
        {
            // LPWStr adds the final terminator, including for the unnamed value.
            return ReadNumbers(key.Handle, packed, (uint)packed.Length + 1, rows, (uint)rows.Length) == 0 ? rows : null;
        }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex)) { return null; }
    }

    // Only fall back before a native write. Retrying a failed verification could overwrite a later edit.
    internal static uint? Write(RegistryKey key, string name, object value, RegistryValueKind kind)
    {
        if (name.Length > 16383 || name.Contains('\0')) return null;
        ulong bits;
        if (kind == RegistryValueKind.DWord && value is int dword) bits = unchecked((uint)dword);
        else if (kind == RegistryValueKind.QWord && value is long qword) bits = unchecked((ulong)qword);
        else return null;
        try { return SetNumber(key.Handle, name, (uint)name.Length + 1, (uint)kind, bits); }
        catch (Exception ex) when (RustEnergyReader.Unavailable(ex)) { return null; }
    }
}
