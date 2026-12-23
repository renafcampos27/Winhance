using FluentAssertions;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Hosting;
using Microsoft.Extensions.Logging;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.UI.Features.Common.Extensions.DI;
using Xunit;

namespace Winhance.UI.Tests.Services;

public class StartupHostTests
{
    [Fact]
    public void DesktopHost_DoesNotInstallUnusedConsoleOrEventLogProviders()
    {
        using var host = CompositionRoot.CreateWinhanceHost().Build();
        host.Services.GetServices<ILoggerProvider>().Should().BeEmpty();
    }
    [Fact]
    public void DesktopHost_UsesApplicationDirectoryAndKeepsFeatureServicesRegistered()
    {
        using var host = CompositionRoot.CreateWinhanceHost().Build();
        Path.GetFullPath(host.Services.GetRequiredService<IHostEnvironment>().ContentRootPath).TrimEnd(Path.DirectorySeparatorChar)
            .Should().Be(Path.GetFullPath(AppContext.BaseDirectory).TrimEnd(Path.DirectorySeparatorChar));
        var registration = host.Services.GetRequiredService<IServiceProviderIsService>();
        registration.IsService(typeof(IUserPreferencesService)).Should().BeTrue();
        registration.IsService(typeof(ITrayPowerPlanService)).Should().BeTrue();
        registration.IsService(typeof(IStartupOrchestrator)).Should().BeTrue();
    }
    [Fact]
    public void PowerPersistenceResolvesAlongsidePowerSelectionWithoutCircularDependencies()
    {
        using var host = CompositionRoot.CreateWinhanceHost().Build();
        host.Services.GetRequiredService<IPowerProfileService>().Should().NotBeNull();
        host.Services.GetRequiredService<Winhance.Core.Features.Optimize.Interfaces.IPowerService>().Should().NotBeNull();
    }

    [Fact]
    public async Task ClosingWaitsForQueuedAutomaticPowerSaves()
    {
        var saved = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Winhance.UI.App.TrackPowerSave(saved.Task);
        var closing = Winhance.UI.App.FlushPowerSavesAsync();
        closing.IsCompleted.Should().BeFalse();
        saved.SetResult();
        await closing.WaitAsync(TimeSpan.FromSeconds(5));
    }

}
