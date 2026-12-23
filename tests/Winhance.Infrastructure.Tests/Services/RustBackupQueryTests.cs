using System.Diagnostics;
using System.ServiceProcess;
using System.Text;
using System.Text.Json;
using Moq;
using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;
using Xunit.Abstractions;

namespace Winhance.Infrastructure.Tests.Services;

public sealed class RustBackupQueryTests(ITestOutputHelper output)
{
    [Fact]
    public async Task LegacyBackupRoundTripsWithoutChangingSource()
    {
        var root = new DirectoryInfo(AppContext.BaseDirectory);
        while (root != null && !Directory.Exists(Path.Combine(root.FullName, "Winhance.UI.Tests", "Fixtures")))
            root = root.Parent;
        Assert.NotNull(root);
        var fixture = Path.Combine(root.FullName, "Winhance.UI.Tests", "Fixtures", "pre-migration-sample.winhance");
        var sources = new List<string> { fixture };
        if (Environment.GetEnvironmentVariable("WINHANCE_BACKUP_SAMPLE") is { Length: > 0 } sample)
            sources.Add(sample);
        foreach (var source in sources)
        {
            var directory = Directory.CreateTempSubdirectory("Winhance-roundtrip-");
            var path = Path.Combine(directory.FullName, "cópia.winhance");
            try
            {
                File.Copy(source, path);
                var files = new FileSystemService();
                var json = await files.ReadAllTextAsync(path);
                Assert.Equal(File.ReadAllText(source), json);
                var config = JsonSerializer.Deserialize<UnifiedConfigurationFile>(json, ConfigFileConstants.JsonOptions)!;
                Assert.Equal("2.0", config.Version);
                new ConfigMigrationService(Mock.Of<ILogService>()).MigrateConfig(config);
                var exported = JsonSerializer.Serialize(config, ConfigFileConstants.JsonOptions);
                await files.WriteAllTextAsync(path, exported);
                Assert.Equal(exported, RustAppData.TryReadConfiguration(path));
                var restored = JsonSerializer.Deserialize<UnifiedConfigurationFile>(await files.ReadAllTextAsync(path), ConfigFileConstants.JsonOptions);
                Assert.Equal(exported, JsonSerializer.Serialize(restored, ConfigFileConstants.JsonOptions));
                output.WriteLine($"Round trip OK, input bytes={new FileInfo(source).Length}");
            }
            finally { File.Delete(path); directory.Delete(); }
        }
    }

    [Fact]
    public void StrictDecodingPreservesBomFormatsAndRejectsBrokenInput()
    {
        var path = Path.Combine(Path.GetTempPath(), $"{Guid.NewGuid():N}.winhance");
        try
        {
            const string text = """{"Label":"Poupança","Value":123456789012345678901.12345}""";
            foreach (var encoding in new Encoding[] { Encoding.UTF8, Encoding.Unicode, Encoding.BigEndianUnicode, Encoding.UTF32, new UTF32Encoding(true,true) })
            {
                File.WriteAllText(path, text, encoding);
                Assert.Equal(text, RustAppData.TryReadConfiguration(path));
            }
            File.WriteAllBytes(path, [123,34,120,34,58,34,255,34,125]);
            Assert.Throws<JsonException>(() => RustAppData.TryReadConfiguration(path));
            File.WriteAllText(path, "[]");
            Assert.Throws<JsonException>(() => RustAppData.TryReadConfiguration(path));
        }
        finally { File.Delete(path); }
    }

    [Fact]
    public async Task ScheduledTasksAgreeWithIndividualComQueries()
    {
        var paths = GamingAndPerformanceOptimizations.GetGamingAndPerformanceOptimizations().Settings
            .SelectMany(s => s.ScheduledTaskSettings ?? []).Select(t => t.TaskPath)
            .Append(@"\WinhanceMissing-404\Example").Distinct().ToArray();
        ScheduledTaskService Scheduler() => new(Mock.Of<ILogService>(), Mock.Of<IFileSystemService>());
        var rows = await Task.Run(() => RustWindowsQueries.Tasks(paths));
        Assert.NotNull(rows);
        Assert.True(rows[^1].Status is unchecked((int)0x80070002) or unchecked((int)0x80070003));
        async Task<bool?[]> Old()
        {
            var service = Scheduler();
            var states = new List<bool?>();
            foreach (var path in paths) states.Add(await service.IsTaskEnabledAsync(path));
            return states.ToArray();
        }
        async Task<bool?[]> Batch()
        {
            var service = Scheduler();
            var states = await service.ReadBatchAsync(paths);
            var results = new List<bool?>();
            foreach (var path in paths)
                results.Add(states.TryGetValue(path, out var state) ? state : await service.IsTaskEnabledAsync(path));
            return results.ToArray();
        }
        Assert.Equal(await Old(), await Batch());
        output.WriteLine($"Task count={paths.Length}, accessible={rows.Count(r => r.Status == 0)}");
        await Measure("Tasks", Old, Batch);
    }

    [Fact]
    public async Task ServiceStatusMatchesWindowsWithoutStartingOrStopping()
    {
        string[] names = ["EventLog", "Schedule", "RpcSs"];
        Task<ServiceControllerStatus?[]> Old() => Task.FromResult(names.Select(name =>
        {
            using var svc = new ServiceController(name);
            return (ServiceControllerStatus?)svc.Status;
        }).ToArray());
        Task<ServiceControllerStatus?[]> Native() => Task.FromResult(names.Select(RustWindowsQueries.Service).ToArray());
        Assert.Equal(await Old(), await Native());
        Assert.Null(RustWindowsQueries.Service("Winhance-Missing-" + Guid.NewGuid()));
        await Measure("Services", Old, Native);
    }

    private async Task Measure<T>(string label, Func<Task<T>> old, Func<Task<T>> current)
    {
        var a = new List<double>();
        var b = new List<double>();
        static async Task Run(Func<Task<T>> read, List<double> samples)
        {
            var start = Stopwatch.GetTimestamp();
            await read();
            samples.Add(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        }
        for (int i = 0; i < 9; i++)
        {
            if (i % 2 == 0) await Run(old, a);
            await Run(current, b);
            if (i % 2 == 1) await Run(old, a);
        }
        output.WriteLine($"{label} median ms old={a.Order().ElementAt(4):F4} new={b.Order().ElementAt(4):F4}");
    }
}
