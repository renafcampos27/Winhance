using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;
using Xunit.Abstractions;

namespace Winhance.Infrastructure.Tests.Services;

public class RustSettingsTests(ITestOutputHelper output)
{
    [Fact]
    public void NativeReadBackMatchesWindowsForEachPowerSource()
    {
        var ops = new PowerValueOperations();
        Assert.Equal(0u, ops.GetActiveScheme(out var scheme));
        var group = Guid.Parse("54533251-82be-4824-96c1-47b60b740d00");
        var minimum = Guid.Parse("893dee8e-2bef-41e0-89c6-b55d0929964c");
        foreach (bool ac in new[] { true, false })
        {
            uint expected;
            var status = ac
                ? Winhance.Core.Features.Common.Native.PowerProf.PowerReadACValueIndex(IntPtr.Zero, ref scheme, ref group, ref minimum, out expected)
                : Winhance.Core.Features.Common.Native.PowerProf.PowerReadDCValueIndex(IntPtr.Zero, ref scheme, ref group, ref minimum, out expected);
            uint actual = 0;
            Assert.Equal(status, PowerValueOperations.Value(scheme, group, minimum, ac ? 1u : 0u, 0, ref actual));
            if (status == 0) Assert.Equal(expected, actual);
        }
    }

    [Fact]
    public void InvalidNativeCommandsAreRejectedBeforeAnyWrite()
    {
        uint value = 0;
        Assert.Equal(87u, PowerValueOperations.Value(Guid.Empty, Guid.Empty, Guid.Empty, 2, 1, ref value));
        Assert.Equal(-5, WindowsDisplayModeApi.ChangeNative("", 0, DisplayMode.Create(), 0, 0));
    }

    [Fact]
    public void NumbersRoundTripAndFailuresDoNotReplay()
    {
        var path = @"Software\WinhanceTest-" + Guid.NewGuid().ToString("N");
        string full = @"HKCU\" + path;
        var service = new WindowsRegistryService(Mock.Of<ILogService>(), Mock.Of<IInteractiveUserService>());
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(path, true, RegistryOptions.Volatile);
            Assert.Equal(0u, RustRegistry.Write(key, "", -1, RegistryValueKind.DWord));
            Assert.Equal(0u, RustRegistry.Write(key, "largo", long.MinValue, RegistryValueKind.QWord));
            Assert.True(service.SetValue(full, "mínimo", 0, RegistryValueKind.DWord));
            Assert.True(service.SetValue(full, "text", "energia", RegistryValueKind.String));
            key.SetValue("bytes", new byte[] { 1, 2, 3 });
            string[] names = ["", "largo", "mínimo", "text", "bytes", "missing"];
            var native = RustRegistry.Read(key, names);
            Assert.NotNull(native);
            Assert.Equal(-1, native[0].Box());
            Assert.Equal(long.MinValue, native[1].Box());
            Assert.Equal(0, native[2].Box());
            Assert.Equal(2u, native[5].Status);
            var results = service.GetBatchValues(names.Select(n => (full, (string?)n)).Append((full, null)));
            Assert.Equal(true, results[full + @"\__KEY_EXISTS__"]);
            foreach (var name in names) Assert.Equal(key.GetValue(name), results[full + "\\" + name]);
            using var readOnly = Registry.CurrentUser.OpenSubKey(path, false)!;
            Assert.Equal(5u, RustRegistry.Write(readOnly, "mínimo", 5, RegistryValueKind.DWord));
            Assert.Equal(0, key.GetValue("mínimo"));

            var queries = Enumerable.Range(0, 32).Select(i => (path: full, name: (string?)$"v{i}")).ToArray();
            for (int i = 0; i < queries.Length; i++) key.SetValue(queries[i].name, i);
            Dictionary<string, object?> Previous()
            {
                var old = new Dictionary<string, object?>();
                foreach (var q in queries)
                {
                    using var opened = Registry.CurrentUser.OpenSubKey(path);
                    old[q.path + "\\" + q.name] = opened?.GetValue(q.name);
                }
                return old;
            }
            Assert.Equal(Previous(), service.GetBatchValues(queries));
            static double Sample(Func<Dictionary<string, object?>> read)
            {
                var start = Stopwatch.GetTimestamp();
                for (int j = 0; j < 20; j++) read();
                return Stopwatch.GetElapsedTime(start).TotalMilliseconds / 20;
            }
            var before = new List<double>();
            var after = new List<double>();
            for (int i = 0; i < 11; i++)
            {
                if (i % 2 == 0) before.Add(Sample(Previous));
                after.Add(Sample(() => service.GetBatchValues(queries)));
                if (i % 2 != 0) before.Add(Sample(Previous));
            }
            output.WriteLine($"32 DWORD median ms old={before.Order().ElementAt(5):F4} new={after.Order().ElementAt(5):F4}");
        }
        finally { Registry.CurrentUser.DeleteSubKey(path, false); }
    }
}
