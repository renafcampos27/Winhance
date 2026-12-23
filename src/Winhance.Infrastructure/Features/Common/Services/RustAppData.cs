using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Winhance.Core.Features.SoftwareApps.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

internal static class RustAppData
{
    private const string Library = "winhance_power.dll";
    private const DllImportSearchPath SearchPath = DllImportSearchPath.AssemblyDirectory | DllImportSearchPath.System32;
    private const uint InvalidData = 13;
    private const uint Cancelled = 1223;
    private const uint CallbackError = 31;
    private static volatile bool _unavailable;

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint VisitBuffer(IntPtr pointer, nuint length);

    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint ShouldCommit();

    [DllImport(Library, EntryPoint = "winhance_read_document", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [DefaultDllImportSearchPaths(SearchPath)]
    private static extern uint ReadDocument(string path, nuint length, VisitBuffer visit);

    [DllImport(Library, EntryPoint = "winhance_read_preferences", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [DefaultDllImportSearchPaths(SearchPath)]
    private static extern uint ReadPreferences(string path, nuint length, out uint usedBackup, VisitBuffer visit);

    [DllImport(Library, EntryPoint = "winhance_write_document", CharSet = CharSet.Unicode, ExactSpelling = true)]
    [DefaultDllImportSearchPaths(SearchPath)]
    private static extern uint WriteDocument(string path, nuint pathLength, string? backupPath, nuint backupLength,
        [In] byte[] bytes, nuint length, ShouldCommit shouldCommit);

    [DllImport(Library, EntryPoint = "winhance_appx_list", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(SearchPath)]
    private static extern uint ListAppx(VisitBuffer visit);

    [DllImport(Library, EntryPoint = "winhance_app_removal_plan", ExactSpelling = true)]
    [DefaultDllImportSearchPaths(SearchPath)]
    private static extern uint PlanRemoval([In] byte[] input, nuint length, VisitBuffer visit);

    internal static string? TryReadConfiguration(string path)
    {
        if (_unavailable) return null;
        try
        {
            var bytes = ReadBuffer(visit => ReadDocument(path, (nuint)path.Length, visit), path);
            // Old backups can use a BOM. Keep File.ReadAllText's encoding detection.
            using var reader = new StreamReader(new MemoryStream(bytes));
            return reader.ReadToEnd();
        }
        catch (Exception ex) when (IsUnavailable(ex))
        {
            _unavailable = true;
            return null;
        }
    }

    internal static (string Json, bool Recovered)? TryReadPreferences(string path)
    {
        if (_unavailable) return null;
        try
        {
            uint recovered = 0;
            var bytes = ReadBuffer(visit => ReadPreferences(path, (nuint)path.Length, out recovered, visit), path);
            return (Encoding.UTF8.GetString(bytes), recovered != 0);
        }
        catch (Exception ex) when (IsUnavailable(ex))
        {
            _unavailable = true;
            return null;
        }
    }

    internal static bool TryWriteDocument(string path, string contents, string? backupPath, CancellationToken ct)
    {
        if (_unavailable) return false;
        ct.ThrowIfCancellationRequested();
        try
        {
            var bytes = Encoding.UTF8.GetBytes(contents);
            var status = WriteDocument(path, (nuint)path.Length, backupPath, (nuint)(backupPath?.Length ?? 0),
                bytes, (nuint)bytes.Length, () => ct.IsCancellationRequested ? 0u : 1u);
            if (status == Cancelled) ct.ThrowIfCancellationRequested();
            if (status == InvalidData) throw new JsonException($"Invalid JSON object for '{path}'.");
            ThrowIfFailed(status, path);
            return true;
        }
        catch (Exception ex) when (IsUnavailable(ex))
        {
            _unavailable = true;
            return false;
        }
    }

    internal static HashSet<string>? TryReadAppx(CancellationToken ct)
    {
        if (_unavailable) return null;
        ct.ThrowIfCancellationRequested();
        var result = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        Exception? callbackError = null;
        try
        {
            uint status = ListAppx((pointer, length) =>
            {
                if (ct.IsCancellationRequested) return 0;
                try
                {
                    if (length != 0)
                        result.Add(Marshal.PtrToStringUni(pointer, checked((int)length))!);
                    return 1;
                }
                catch (Exception ex)
                {
                    callbackError = ex;
                    return 0;
                }
            });
            ct.ThrowIfCancellationRequested();
            if (callbackError != null)
                throw new InvalidOperationException("Could not read the native package name.", callbackError);
            if (status != 0)
                throw new InvalidOperationException($"Windows package discovery returned 0x{status:X8}.");
            return result;
        }
        catch (Exception ex) when (IsUnavailable(ex))
        {
            _unavailable = true;
            return null;
        }
    }

    internal sealed record RemovalPlan(
        List<string> Packages, List<string> Capabilities, List<string> OptionalFeatures, List<string> SpecialApps);

    internal static RemovalPlan? TryPlanRemoval(List<ItemDefinition> apps)
    {
        if (_unavailable) return null;
        try
        {
            var input = JsonSerializer.SerializeToUtf8Bytes(apps.Select(app => new
            {
                hasDedicatedScript = app.RemovalScript != null,
                capability = app.CapabilityName,
                feature = app.OptionalFeatureName,
                packages = app.AppxPackageName,
            }));
            var output = ReadBuffer(visit => PlanRemoval(input, (nuint)input.Length, visit), "Windows app removal plan");
            return JsonSerializer.Deserialize<RemovalPlan>(output, JsonSerializerOptions.Web)
                ?? throw new JsonException("The native removal plan was empty.");
        }
        catch (Exception ex) when (IsUnavailable(ex))
        {
            _unavailable = true;
            return null;
        }
    }

    private static byte[] ReadBuffer(Func<VisitBuffer, uint> read, string source)
    {
        byte[]? bytes = null;
        Exception? callbackError = null;
        var status = read((pointer, length) =>
        {
            try
            {
                bytes = new byte[checked((int)length)];
                if (bytes.Length != 0)
                    Marshal.Copy(pointer, bytes, 0, bytes.Length);
                return 0;
            }
            catch (Exception ex)
            {
                callbackError = ex;
                return CallbackError;
            }
        });
        if (callbackError != null)
            throw new IOException("Could not copy the native data.", callbackError);
        if (status == InvalidData)
            throw new JsonException($"Invalid JSON in '{source}'.");
        ThrowIfFailed(status, source);
        return bytes ?? throw new IOException("The native operation did not return data.");
    }

    private static void ThrowIfFailed(uint status, string path)
    {
        if (status == 0) return;
        var error = new Win32Exception(unchecked((int)status));
        if (status == 2) throw new FileNotFoundException(error.Message, path, error);
        if (status == 3) throw new DirectoryNotFoundException(error.Message, error);
        if (status == 5) throw new UnauthorizedAccessException(error.Message, error);
        throw new IOException($"'{path}' — {error.Message}", error);
    }

    private static bool IsUnavailable(Exception ex) =>
        ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException;
}
