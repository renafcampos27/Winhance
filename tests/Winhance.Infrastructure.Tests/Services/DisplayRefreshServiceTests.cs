using System.Text.Json;
using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class DisplayRefreshServiceTests
{
    private readonly Mock<IUserPreferencesService> _preferences = new();
    private readonly Mock<IPowerSettingsQueryService> _plans = new();
    private readonly FakePower _power = new();
    private readonly FakeDisplays _displays = new();
    private Dictionary<string, List<DisplayRefreshPreference>> _stored = new();
    private readonly DisplayRefreshService _service;
    private readonly Guid _other = Guid.NewGuid();
    public DisplayRefreshServiceTests()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(DisplayRefreshService.ProfilesKey, It.IsAny<Dictionary<string, List<DisplayRefreshPreference>>>()))
            .ReturnsAsync(() => _stored);
        _preferences.Setup(p => p.SetPreferenceAsync(DisplayRefreshService.ProfilesKey, It.IsAny<Dictionary<string, List<DisplayRefreshPreference>>>()))
            .Callback<string, Dictionary<string, List<DisplayRefreshPreference>>>((_, value) =>
                _stored = JsonSerializer.Deserialize<Dictionary<string, List<DisplayRefreshPreference>>>(JsonSerializer.Serialize(value))!)
            .ReturnsAsync(OperationResult.Succeeded());
        _plans.Setup(p => p.GetAvailablePowerPlansAsync()).ReturnsAsync(() => new List<PowerPlan>
            { new() { Guid = _power.Active.ToString(), Name = "Active" }, new() { Guid = _other.ToString(), Name = "Other" } });
        _service = Create();
    }
    private DisplayRefreshService Create() => new(_preferences.Object, _displays, _power, _plans.Object, Mock.Of<ILogService>());

    [Fact]
    public async Task RecoveredPanelIsShownOnceAndAppliedOnTheActivePlanWithoutRewritingPreferences()
    {
        var active = _power.Active.ToString();
        _stored[active] = [new("old-panel", 144), new("monitor-A", 144)];
        _stored[_other.ToString()] = [new("old-panel", 60)];
        var inventory = _displays.GetDisplays();
        (await _service.GetProfileAsync(active, inventory)).Should().Equal(new DisplayRefreshPreference("monitor-A", 144));
        (await _service.GetProfileAsync(_other.ToString(), inventory)).Should().Equal(new DisplayRefreshPreference("monitor-A", 60));
        _displays.Reads.Should().Be(1);
        var result = await _service.ApplyActiveAsync();
        result.Should().Be(new DisplayRefreshResult(true, false, 1));
        _power.Active = _other;
        (await Create().ApplyActiveAsync()).Should().Be(new DisplayRefreshResult(true, false, 1));
        _displays.Writes.Should().Equal(("monitor-A", 144), ("monitor-A", 60));
        _stored[active].Should().HaveCount(2);
        _stored[_other.ToString()].Single().MonitorId.Should().Be("old-panel");
    }

    [Fact]
    public async Task SavingConsolidatesOnlyMatchingAliasesAndKeepsDisconnectedScreensAndOtherRates()
    {
        var active = _power.Active.ToString();
        _stored[active] = [new("old-panel", 144), new("monitor-A", 144), new("external", 75)];
        _stored[_other.ToString()] = [new("old-panel", 144)];
        (await _service.SaveAsync(_other.ToString(), "monitor-A", 60)).Saved.Should().BeTrue();
        _stored[active].Should().Equal(new DisplayRefreshPreference("monitor-A", 144), new DisplayRefreshPreference("external", 75));
        _stored[_other.ToString()].Should().Equal(new DisplayRefreshPreference("monitor-A", 60));
        _displays.Writes.Should().BeEmpty();
        (await Create().SaveAsync(_other.ToString(), "monitor-A", 60)).Saved.Should().BeTrue();
        _stored[_other.ToString()].Should().ContainSingle();
    }

    [Fact]
    public async Task ExactChoiceWinsAndConflictingAliasesWithoutAnExactChoiceNeverWrite()
    {
        var active = _power.Active.ToString();
        _stored[active] = [new("old-panel", 144), new("monitor-A", 60)];
        (await _service.ApplyActiveAsync()).Should().Be(new DisplayRefreshResult(true, false, 1));
        _stored[active] = [new("old-panel", 144), new("older-panel", 60)];
        (await _service.ApplyActiveAsync()).Success.Should().BeFalse();
        _displays.Writes.Should().BeEmpty();
        (await _service.SaveAsync(active, "monitor-A", 144)).Success.Should().BeTrue();
        _stored[active].Should().Equal(new DisplayRefreshPreference("monitor-A", 144));
    }

    [Fact]
    public async Task StaleTopologyOrUnsupportedModeCannotRedirectOrChangeResolution()
    {
        _stored[_power.Active.ToString()] = [new("old-panel", 144)];
        _displays.MissingA = true;
        (await _service.ApplyActiveAsync()).Pending.Should().BeTrue();
        _displays.MissingA = false;
        _displays.Only60 = true;
        (await _service.ApplyActiveAsync()).Success.Should().BeFalse();
        _displays.Writes.Should().BeEmpty();
    }

    [Fact] public async Task NoOptInDoesNotEnumerateOrWriteDisplays()
    {
        (await _service.ApplyActiveAsync()).Success.Should().BeTrue();
        _displays.Reads.Should().Be(0); _displays.Writes.Should().BeEmpty();
    }
    [Fact] public async Task SilentDriverOverrideIsCorrectedAndStableChecksDoNotEnumerateModesOrWrite()
    {
        _stored[_power.Active.ToString()] = new() { new("monitor-A", 60) };
        var displays = new Mock<IDisplayRefreshOperations>();
        int current = 60;
        displays.Setup(d => d.GetCurrentDisplays()).Returns(() => new[] { new DisplayRefreshInfo("monitor-A", "Main", 1920, 1080, current, Array.Empty<int>()) });
        displays.Setup(d => d.GetDisplays()).Returns(() => new[] { new DisplayRefreshInfo("monitor-A", "Main", 1920, 1080, current, new[] { 60, 144 }) });
        displays.Setup(d => d.SetRefreshRate("monitor-A", 60)).Callback(() => current = 60).Returns(OperationResult.Succeeded());
        var service = new DisplayRefreshService(_preferences.Object, displays.Object, _power, _plans.Object, Mock.Of<ILogService>());
        (await service.ApplyActiveAsync()).AppliedCount.Should().Be(1);
        displays.Verify(d => d.GetDisplays(), Times.Never);
        current = 144; // Driver changes the rate after startup without a power/display notification.
        (await service.ApplyActiveAsync()).Success.Should().BeTrue();
        current.Should().Be(60);
        (await service.ApplyActiveAsync()).Success.Should().BeTrue();
        displays.Verify(d => d.GetDisplays(), Times.Once);
        displays.Verify(d => d.SetRefreshRate("monitor-A", 60), Times.Once);
        _preferences.Verify(p => p.SetPreferenceAsync(DisplayRefreshService.ProfilesKey, It.IsAny<Dictionary<string, List<DisplayRefreshPreference>>>()), Times.Never);
    }
    [Fact] public async Task SavingActivePlanPersistsAndAppliesOnlyItsConfiguredMonitor()
    {
        var result = await _service.SaveAsync(_power.Active.ToString(), "monitor-A", 144);
        result.Should().Be(new DisplayRefreshResult(true, true, 1));
        _stored[_power.Active.ToString()].Should().ContainSingle().Which.Hertz.Should().Be(144);
        _displays.Writes.Should().Equal(("monitor-A", 144));
        _power.Activations.Should().Be(0);
    }
    [Fact] public async Task InactiveProfileWaitsForItsPlanAndSurvivesSerializationAndRecreation()
    {
        (await _service.SaveAsync(_other.ToString(), "monitor-B", 60)).AppliedCount.Should().Be(0);
        _displays.Writes.Should().BeEmpty();
        _power.Active = _other;
        (await Create().ApplyActiveAsync()).AppliedCount.Should().Be(1);
        _displays.Writes.Should().Equal(("monitor-B", 60));
    }
    [Fact] public async Task PlansCanHaveDifferentRatesWithoutOverwritingEachOther()
    {
        var first = _power.Active;
        await _service.SaveAsync(first.ToString(), "monitor-A", 144);
        await _service.SaveAsync(_other.ToString(), "monitor-A", 60);
        _power.Active = _other;
        await _service.ApplyActiveAsync();
        _power.Active = first;
        await _service.ApplyActiveAsync();
        _displays.Writes.Select(w => w.Item2).Should().Equal(144, 60, 144);
    }
    [Theory] [InlineData(0)] [InlineData(1)] [InlineData(75)] [InlineData(999)]
    public async Task UnsupportedRateNeverWritesPreferencesOrWindows(int hertz)
    {
        (await _service.SaveAsync(_power.Active.ToString(), "monitor-A", hertz)).Success.Should().BeFalse();
        _stored.Should().BeEmpty(); _displays.Writes.Should().BeEmpty();
    }
    [Fact] public async Task FailedStorageDoesNotChangeWindowsOrPriorInMemoryProfile()
    {
        await _service.SaveAsync(_other.ToString(), "monitor-A", 60);
        _preferences.Setup(p => p.SetPreferenceAsync(DisplayRefreshService.ProfilesKey, It.IsAny<Dictionary<string, List<DisplayRefreshPreference>>>()))
            .ReturnsAsync(OperationResult.Failed("Disk full"));
        var result = await _service.SaveAsync(_other.ToString(), "monitor-A", 144);
        result.Saved.Should().BeFalse(); result.Error.Should().Contain("Disk full");
        _stored[_other.ToString()].Single().Hertz.Should().Be(60); _displays.Writes.Should().BeEmpty();
    }
    [Fact] public async Task WindowsFailureRetainsDesiredValueButIsNotReportedAsApplied()
    {
        _displays.Failure = "Driver rejected mode";
        var result = await _service.SaveAsync(_power.Active.ToString(), "monitor-A", 144);
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue(); result.AppliedCount.Should().Be(0);
        _stored[_power.Active.ToString()].Single().Hertz.Should().Be(144);
    }
    [Fact] public async Task DisconnectedMonitorIsSkippedWithoutRedirectingToAnotherMonitor()
    {
        await _service.SaveAsync(_other.ToString(), "monitor-A", 144);
        _displays.MissingA = true; _power.Active = _other;
        var pending = await _service.ApplyActiveAsync();
        pending.AppliedCount.Should().Be(0); pending.Pending.Should().BeTrue();
        _displays.Writes.Should().BeEmpty();
        _displays.MissingA = false;
        var confirmed = await _service.ApplyActiveAsync();
        confirmed.AppliedCount.Should().Be(1); confirmed.Pending.Should().BeFalse();
    }
    [Fact] public async Task UnchangedRemovesOnlyThisMonitorAndDoesNotRestoreOrWriteAnyRate()
    {
        await _service.SaveAsync(_other.ToString(), "monitor-A", 144);
        await _service.SaveAsync(_other.ToString(), "monitor-B", 60);
        _displays.MissingA = true;
        (await _service.SaveAsync(_other.ToString(), "monitor-A", null)).Success.Should().BeTrue();
        _stored[_other.ToString()].Should().ContainSingle().Which.MonitorId.Should().Be("monitor-B");
        _displays.Writes.Should().BeEmpty();
    }
    [Fact] public async Task ChangedResolutionWithUnsupportedSavedHzDoesNotForceAnotherResolution()
    {
        await _service.SaveAsync(_other.ToString(), "monitor-A", 144);
        _power.Active = _other; _displays.Only60 = true;
        var result = await _service.ApplyActiveAsync();
        result.Success.Should().BeFalse(); _displays.Writes.Should().BeEmpty();
        _stored[_other.ToString()].Single().Hertz.Should().Be(144);
    }
    [Fact] public async Task DeletedPlanCannotBeConfiguredOrCreated()
    {
        (await _service.SaveAsync(Guid.NewGuid().ToString(), "monitor-A", 60)).Saved.Should().BeFalse();
        _stored.Should().BeEmpty(); _displays.Writes.Should().BeEmpty(); _power.Activations.Should().Be(0);
    }
    [Fact] public async Task ActiveReadFailureAfterPersistenceIsExplicit()
    {
        _power.ReadError = 5;
        var result = await _service.SaveAsync(_power.Active.ToString(), "monitor-A", 60);
        result.Saved.Should().BeTrue(); result.Success.Should().BeFalse(); _displays.Writes.Should().BeEmpty();
    }
    private sealed class FakeDisplays : IDisplayRefreshOperations
    {
        public string? ResolveInternalPanel(string savedId) =>
            savedId is "old-panel" or "older-panel" ? "monitor-A" : null;
        public int Reads;
        public bool MissingA, Only60;
        public string? Failure;
        private readonly Dictionary<string, int> _rates = new() { ["monitor-A"] = 60, ["monitor-B"] = 144 };
        public List<(string, int)> Writes = new();
        public IReadOnlyList<DisplayRefreshInfo> GetDisplays()
        {
            Reads++;
            var displays = new List<DisplayRefreshInfo> { new("monitor-B", "Secondary", 1920, 1080, _rates["monitor-B"], new[] { 60, 144 }) };
            if (!MissingA) displays.Add(new("monitor-A", "Main", 2560, 1440, _rates["monitor-A"], Only60 ? new[] { 60 } : new[] { 60, 144 }));
            return displays;
        }
        public OperationResult SetRefreshRate(string monitorId, int hertz)
        {
            Writes.Add((monitorId, hertz));
            if (Failure != null) return OperationResult.Failed(Failure);
            _rates[monitorId] = hertz;
            return OperationResult.Succeeded();
        }
    }
    private sealed class FakePower : IPowerValueOperations
    {
        public Guid Active = Guid.NewGuid();
        public int Activations;
        public uint ReadError;
        public uint GetActiveScheme(out Guid scheme) { scheme = Active; return ReadError; }
        public uint Activate(Guid scheme) { Activations++; throw new Exception("Refresh profiles must not activate power plans"); }
        public uint Read(Guid a, Guid b, Guid c, bool ac, out uint value) { value = 0; throw new NotSupportedException(); }
        public uint Write(Guid a, Guid b, Guid c, bool ac, uint value) => throw new NotSupportedException();
    }
}
