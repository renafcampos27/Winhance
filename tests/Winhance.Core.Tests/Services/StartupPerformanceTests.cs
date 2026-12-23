using System.Reflection;
using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Helpers;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Common.Services;
using Xunit;

namespace Winhance.Core.Tests.Services;

public sealed class StartupPerformanceTests : IDisposable
{
    private readonly string _directory = Path.Combine(Path.GetTempPath(), "WinhanceStartupTests", Guid.NewGuid().ToString("N"));
    private LogService CreateLog(ISystemInfoProvider provider)
    {
        Directory.CreateDirectory(_directory);
        var log = new LogService();
        typeof(LogService).GetField("_logPath", BindingFlags.Instance | BindingFlags.NonPublic)!
            .SetValue(log, Path.Combine(_directory, "test.log"));
        log.SetSystemInfoProvider(provider);
        return log;
    }
    private static string ReadLog(LogService log)
    {
        var path = log.GetLogPath();
        log.Dispose();
        return File.ReadAllText(path);
    }
    [Fact]
    public void FastLog_DoesNotCollectHardwareBeforeTheWindowCanOpen()
    {
        var provider = new Mock<ISystemInfoProvider>(MockBehavior.Strict);
        using var log = CreateLog(provider.Object);
        log.StartLogWithoutDiagnostics();
        log.LogInformation("Window can be shown");
        provider.Verify(p => p.Collect(), Times.Never);
        ReadLog(log).Should().Contain("Window can be shown");
    }
    [Fact]
    public void DeferredDiagnostics_AreCollectedOnceAndRetainedInLog()
    {
        var provider = new Mock<ISystemInfoProvider>();
        provider.Setup(p => p.Collect()).Returns(new SystemInfo { Cpu = "test CPU", OperatingSystem = "test OS" });
        using var log = CreateLog(provider.Object);
        log.StartLogWithoutDiagnostics();
        log.WriteSystemDiagnostics(); log.WriteSystemDiagnostics();
        provider.Verify(p => p.Collect(), Times.Once);
        ReadLog(log).Should().Contain("test CPU").And.Contain("test OS");
    }
    [Fact]
    public void DiagnosticFailure_DoesNotStopApplicationLogging()
    {
        var provider = new Mock<ISystemInfoProvider>();
        provider.Setup(p => p.Collect()).Throws(new InvalidOperationException("WMI unavailable"));
        using var log = CreateLog(provider.Object);
        log.StartLogWithoutDiagnostics(); log.WriteSystemDiagnostics(); log.LogInformation("Still usable");
        ReadLog(log).Should().Contain("WMI unavailable").And.Contain("Still usable");
    }
    [Theory]
    [InlineData("Settings")] [InlineData("Optimize")] [InlineData("Customize")] [InlineData("SoftwareApps")]
    public void LastVisitedSupportedSection_IsRestored(string tag) => StartupPageSelection.Resolve(tag).Should().Be(tag);
    [Theory]
    [InlineData(null)] [InlineData("")] [InlineData("AdvancedTools")] [InlineData("unknown")]
    public void MissingOrHeavySection_DefaultsToSettingsWithoutSoftwareInventory(string? tag) =>
        StartupPageSelection.Resolve(tag).Should().Be("Settings");
    public void Dispose()
    {
        var expected = Path.GetFullPath(Path.Combine(Path.GetTempPath(), "WinhanceStartupTests")) + Path.DirectorySeparatorChar;
        if (Path.GetFullPath(_directory).StartsWith(expected, StringComparison.OrdinalIgnoreCase) && Directory.Exists(_directory)) Directory.Delete(_directory, true);
    }
}
