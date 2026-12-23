using System.Diagnostics;
using System.Runtime.InteropServices;
using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;
using Xunit.Abstractions;

namespace Winhance.Infrastructure.Tests.Services;

public class RustEnergyReaderTests(ITestOutputHelper output)
{
    [Fact]
    public async Task RequestedPowerValuesMatchWindowsIncludingMissingAndZero()
    {
        Marshal.SizeOf<RustEnergyReader.Request>().Should().Be(44);
        var service = new PowerSettingsQueryService(Mock.Of<ILogService>());
        var keys = PowerOptimizations.GetPowerOptimizations().Settings
            .Where(s => s.PowerCfgSettings?.Count > 0)
            .SelectMany(s => s.PowerCfgSettings!).DistinctBy(s => s.SettingGuid).ToArray();
        var all = await service.GetAllPowerSettingsACDCAsync();
        var requested = RustEnergyReader.TryRead(service, keys);
        requested.Should().NotBeNull();
        var relevant = keys.Select(k => k.SettingGuid).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var expected = all.Where(p => relevant.Contains(p.Key)).ToDictionary(p => p.Key, p => p.Value);
        requested.Should().BeEquivalentTo(expected);
        RustEnergyReader.TryRead(service, [keys[0] with { SettingGuid = "invalid" }]).Should().BeNull();
        output.WriteLine($"Windows inventory {all.Count}, requested {keys.Length}, matched {requested!.Count}");
        await Compare("AC/DC", async () => { await service.GetAllPowerSettingsACDCAsync(); },
            async () => { await service.ReadRequestedAsync(keys); });
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task DisplayIdentitiesAndRelevantModesMatchWindows(bool full)
    {
        var managed = WindowsDisplayModeApi.ReadManaged(full);
        var native = RustEnergyReader.TryDisplays(full);
        native.Should().NotBeNull();
        native!.Count.Should().Be(managed.Count);
        foreach (var screen in managed)
        {
            var actual = native.Single(s => s.MonitorId == screen.MonitorId);
            actual.DeviceName.Should().Be(screen.DeviceName);
            actual.Name.Should().Be(screen.Name);
            actual.Current.Should().Be(screen.Current);
            var current = screen.Current;
            actual.Modes.Should().Equal(screen.Modes.Where(m => m.Width == current.Width &&
                m.Height == current.Height && m.Orientation == current.Orientation &&
                m.BitsPerPixel == current.BitsPerPixel && m.Frequency > 1));
        }
        // Synchronous operations only. This measures CLR allocation traffic,
        // excluding native allocations and process working set.
        static long Allocations(Func<object?> read)
        {
            long start = GC.GetAllocatedBytesForCurrentThread();
            var value = read();
            long bytes = GC.GetAllocatedBytesForCurrentThread() - start;
            GC.KeepAlive(value);
            return bytes;
        }
        var oldBytes = Allocations(() => WindowsDisplayModeApi.ReadManaged(full));
        var newBytes = Allocations(() => RustEnergyReader.TryDisplays(full));
        output.WriteLine($"Displays full={full} managed allocation bytes baseline={oldBytes} shared={newBytes}");
        await Compare($"Displays full={full}",
            () => { WindowsDisplayModeApi.ReadManaged(full); return Task.CompletedTask; },
            () => { RustEnergyReader.TryDisplays(full); return Task.CompletedTask; });
    }

    private async Task Compare(string name, Func<Task> baseline, Func<Task> candidate)
    {
        var a = new List<double>();
        var b = new List<double>();
        static async Task Measure(Func<Task> run, List<double> samples)
        {
            var start = Stopwatch.GetTimestamp();
            await run();
            samples.Add(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        }
        await baseline();
        await candidate();
        for (int i = 0; i < 11; i++)
        {
            if (i % 2 == 0) await Measure(baseline, a);
            await Measure(candidate, b);
            if (i % 2 != 0) await Measure(baseline, a);
        }
        output.WriteLine($"{name} median ms managed={a.Order().ElementAt(5):F3} shared={b.Order().ElementAt(5):F3}");
    }
}
