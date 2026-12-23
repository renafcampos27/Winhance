using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class PowerProfileServiceTests
{
    private readonly Mock<IUserPreferencesService> _preferences = new();
    private readonly Mock<IPowerSettingsQueryService> _query = new();
    private readonly Mock<IHardwareDetectionService> _hardware = new();
    private readonly FakePower _native = new();
    private Dictionary<string, PowerProfileSnapshot> _stored = new();
    private readonly PowerProfileService _service;
    public PowerProfileServiceTests()
    {
        _hardware.Setup(h => h.HasBatteryAsync()).ReturnsAsync(true);
        _query.Setup(q => q.GetAvailablePowerPlansAsync()).ReturnsAsync(() => new List<PowerPlan> { new() { Guid = _native.Active.ToString(), Name = "Personal" } });
        _preferences.Setup(p => p.GetPreferenceAsync(PowerProfileService.ProfilesKey, It.IsAny<Dictionary<string, PowerProfileSnapshot>>())).ReturnsAsync(() => _stored);
        _preferences.Setup(p => p.GetPreferenceAsync(PowerProfileService.AutoApplyKey, true)).ReturnsAsync(true);
        _preferences.Setup(p => p.SetPreferenceAsync(PowerProfileService.ProfilesKey, It.IsAny<Dictionary<string, PowerProfileSnapshot>>()))
            .Callback<string, Dictionary<string, PowerProfileSnapshot>>((_, profiles) => _stored = System.Text.Json.JsonSerializer.Deserialize<Dictionary<string, PowerProfileSnapshot>>(System.Text.Json.JsonSerializer.Serialize(profiles))!).ReturnsAsync(OperationResult.Succeeded());
        _service = new(_preferences.Object, _native, _query.Object, _hardware.Object, Mock.Of<ILogService>());
    }
    private string Plan => _native.Active.ToString();
    private static PowerProfileEdit Percent(int ac = 35, int dc = 15) => new("processor-min-state", "Minimum CPU", ac, dc);

    [Fact] public async Task SaveAppliesAndVerifiesIndependentPercentagesAndModes()
    {
        var edits = new[] { Percent(), new PowerProfileEdit("processor-performance-boost-mode", "Boost", 2, 1) };
        var result = await _service.SaveAndApplyAsync(Plan, edits);
        result.Should().Be(new PowerProfileResult(true, true, 4));
        var values = _stored[Plan].Values;
        values.Where(v => v.SettingId == "processor-min-state").Select(v => v.Value).Should().Equal(35u,15u);
        _native.Writes.Should().HaveCount(4); _native.Activations.Should().Be(1);
        foreach (var entry in values) _native.Values[(entry.Setting,entry.Ac)].Should().Be(entry.Value);
    }
    [Fact] public async Task SavedDataSurvivesServiceRecreationAndRestoresOnlyMatchingPlan()
    {
        var original = Plan;
        (await _service.SaveAndApplyAsync(original, new[] { Percent() })).Success.Should().BeTrue();
        _native.Values.Clear();
        var recreated = new PowerProfileService(_preferences.Object, _native, _query.Object, _hardware.Object, Mock.Of<ILogService>());
        (await recreated.ApplySavedAsync(original)).VerifiedCount.Should().Be(2);
        _native.Active = Guid.NewGuid(); _native.Values.Clear(); _native.Writes.Clear();
        (await recreated.ApplySavedAsync(Plan)).Saved.Should().BeFalse(); _native.Writes.Should().BeEmpty();
        _stored.Should().ContainKey(original);
    }
    [Fact] public async Task SwitchingActivePlanBeforeSaveRejectsWithoutPersistenceOrWrites()
    {
        var other = Guid.NewGuid().ToString();
        var result = await _service.SaveAndApplyAsync(other, new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeFalse(); _stored.Should().BeEmpty(); _native.Writes.Should().BeEmpty();
    }
    [Theory] [InlineData(-1)] [InlineData(101)]
    public async Task InvalidPercentageNeverChangesWindowsOrSavedProfile(int value)
    {
        (await _service.SaveAndApplyAsync(Plan, new[] { Percent(value) })).Saved.Should().BeFalse();
        _stored.Should().BeEmpty(); _native.Writes.Should().BeEmpty();
    }
    [Fact] public async Task StorageFailurePreventsAnyWindowsWrite()
    {
        _preferences.Setup(p => p.SetPreferenceAsync(PowerProfileService.ProfilesKey, It.IsAny<Dictionary<string, PowerProfileSnapshot>>())).ReturnsAsync(OperationResult.Failed("Disk unavailable"));
        var result = await _service.SaveAndApplyAsync(Plan,new[] { Percent() });
        result.Saved.Should().BeFalse(); result.Error.Should().Contain("Disk unavailable"); _native.Writes.Should().BeEmpty();
    }
    [Fact] public async Task ReadBackMismatchIsReportedAsSavedButNotApplied()
    {
        _native.IgnoreWrites = true;
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue(); result.VerifiedCount.Should().Be(0);
        _stored[Plan].Values[0].Value.Should().Be(35);
    }
    [Fact] public async Task FailedSecondWriteRollsBackFirstAndRetainsDesiredValuesForRetry()
    {
        _native.FailNextDcWrite = true;
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue();
        _native.Values.Values.Should().OnlyContain(v => v == 5);
        (await _service.ApplySavedAsync(Plan)).Success.Should().BeTrue();
    }
    [Fact] public async Task ActivationThatOverridesValueCannotBeReportedAsApplied()
    {
        _native.OverrideOnActivation = true;
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue(); result.Error.Should().Contain("pedido 35%").And.Contain("99%").And.Contain("Rollback could not be confirmed");
    }
    [Fact] public async Task DesktopDoesNotWriteOrInventBatteryValues()
    {
        _hardware.Setup(h => h.HasBatteryAsync()).ReturnsAsync(false);
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent() with { DcValue = null } });
        result.Success.Should().BeTrue(); result.VerifiedCount.Should().Be(1);
        _stored[Plan].Values.Should().OnlyContain(v => v.Ac); _native.Writes.Should().OnlyContain(v => v.Ac);
    }
    [Fact] public async Task UnknownCustomModePreservesActualNativeValueInsteadOfMappingToZero()
    {
        var definition = PowerOptimizations.GetPowerOptimizations().Settings.First(s => s.Id == "processor-performance-boost-mode");
        var guid = Guid.Parse(definition.PowerCfgSettings![0].SettingGuid);
        _native.Values[(guid,true)] = 7; _native.Values[(guid,false)] = 8;
        var custom = Winhance.Core.Features.Common.Constants.ComboBoxConstants.CustomStateIndex;
        var result = await _service.SaveAndApplyAsync(Plan, new[] { new PowerProfileEdit(definition.Id, "Boost", custom, custom) });
        result.Success.Should().BeTrue(); _stored[Plan].Values.Select(v => v.Value).Should().Equal(7u,8u);
    }
    [Fact] public async Task DisabledAutomaticReapplicationStillAllowsExplicitSaveAndApply()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(PowerProfileService.AutoApplyKey, true)).ReturnsAsync(false);
        (await _service.SaveAndApplyAsync(Plan,new[] { Percent() })).Success.Should().BeTrue();
        _native.Writes.Clear();
        (await _service.ApplySavedAsync(Plan)).Saved.Should().BeFalse(); _native.Writes.Should().BeEmpty();
    }
    [Fact] public async Task UnavailablePlanIsNotCreatedOrApplied()
    {
        _query.Setup(q => q.GetAvailablePowerPlansAsync()).ReturnsAsync(new List<PowerPlan>());
        (await _service.SaveAndApplyAsync(Plan,new[] { Percent() })).Saved.Should().BeFalse(); _native.Writes.Should().BeEmpty();
    }
    [Fact] public async Task CorruptedSavedAddressIsRejectedBeforeAnyWrite()
    {
        (await _service.SaveAndApplyAsync(Plan,new[] { Percent() })).Success.Should().BeTrue();
        _stored[Plan].Values[0] = _stored[Plan].Values[0] with { Setting = Guid.NewGuid() };
        _native.Writes.Clear();
        (await _service.ApplySavedAsync(Plan)).Success.Should().BeFalse(); _native.Writes.Should().BeEmpty();
    }
    [Fact] public async Task DuplicateSettingsAreRejectedBeforeSavingOrApplying()
    {
        (await _service.SaveAndApplyAsync(Plan,new[] { Percent(),Percent() })).Saved.Should().BeFalse();
        _native.Writes.Should().BeEmpty(); _stored.Should().BeEmpty();
    }
    [Fact] public async Task PreflightReadFailureLeavesAllWindowsValuesUnchangedButKeepsDesiredProfile()
    {
        _native.ReadError = 5;
        var result = await _service.SaveAndApplyAsync(Plan,new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue(); _native.Writes.Should().BeEmpty();
    }

    [Fact] public async Task ActivePlanChangedDuringSaveDoesNotWriteToOrReactivateTheNewPlan()
    {
        var expected = Plan;
        _native.ChangeActiveAfterWrite = true;
        var result = await _service.SaveAndApplyAsync(expected,new[] { Percent() });
        result.Success.Should().BeFalse(); result.Saved.Should().BeTrue();
        _native.Writes.Should().OnlyContain(w => w.Scheme.ToString() == expected);
        _native.Active.ToString().Should().NotBe(expected); _native.Activations.Should().Be(0);
    }

    [Fact] public async Task TimeModeStoresWindowsSecondsRatherThanTheSelectionIndex()
    {
        var result = await _service.SaveAndApplyAsync(Plan,new[] { new PowerProfileEdit("power-display-timeout","Display",2,3) });
        result.Success.Should().BeTrue(); _stored[Plan].Values.Select(v => v.Value).Should().Equal(120u,180u);
    }

    [Theory]
    [InlineData(0)]
    [InlineData(20)]
    [InlineData(60)]
    public async Task DiskTimeoutWithLargeDeclaredMaximumSavesNormalMinutesWithoutOverflow(int minutes)
    {
        var result = await _service.SaveAndApplyAsync(Plan,new[] { new PowerProfileEdit("power-harddisk-timeout","Disk timeout",minutes,minutes) });
        result.Success.Should().BeTrue(result.Error);
        result.Saved.Should().BeTrue();
        _stored[Plan].Values.Select(v => v.Value).Should().Equal((uint)(minutes*60),(uint)(minutes*60));
        (await _service.ApplySavedAsync(Plan)).Success.Should().BeTrue();
    }

    [Fact] public async Task UnrepresentableDiskTimeoutReportsSettingAndKeepsPreviousProfile()
    {
        (await _service.SaveAndApplyAsync(Plan,new[] { Percent() })).Success.Should().BeTrue();
        var previous = _stored[Plan]; _native.Writes.Clear();
        var result = await _service.SaveAndApplyAsync(Plan,new[] { new PowerProfileEdit("power-harddisk-timeout","Disk timeout",int.MaxValue,int.MaxValue) });
        result.Success.Should().BeFalse(); result.Saved.Should().BeFalse();
        result.Error.Should().Contain("Disk timeout").And.NotContain("overflow");
        _stored[Plan].Should().BeSameAs(previous); _native.Writes.Should().BeEmpty();
    }

    [Fact] public async Task SavingTheCompletePowerCatalogIncludesDiskTimeoutAndProcessorPercentages()
    {
        var edits = PowerOptimizations.GetPowerOptimizations().Settings.Where(s => s.PowerCfgSettings?.Count > 0)
            .Select(s => new PowerProfileEdit(s.Id,s.Name,
                s.Id == "power-harddisk-timeout" ? 20 : s.Id == "processor-max-state" ? 35 : s.NumericRange?.MinValue ?? 0,
                s.Id == "power-harddisk-timeout" ? 20 : s.Id == "processor-max-state" ? 35 : s.NumericRange?.MinValue ?? 0)).ToArray();
        var result = await _service.SaveAndApplyAsync(Plan,edits);
        result.Success.Should().BeTrue(result.Error);
        _stored[Plan].Values.Where(v => v.SettingId == "processor-max-state").Should().OnlyContain(v => v.Value == 35);
        _stored[Plan].Values.Where(v => v.SettingId == "power-harddisk-timeout").Should().OnlyContain(v => v.Value == 1200);
    }

    [Fact] public async Task ZeroPercentSurvivesJsonSaveAndReloadAndProducesTerminalProgress()
    {
        var progress = new Mock<ITaskProgressService>(); progress.Setup(p => p.IsTaskRunning).Returns(true);
        var service = new PowerProfileService(_preferences.Object,_native,_query.Object,_hardware.Object,Mock.Of<ILogService>(),progress.Object);
        var result = await service.SaveAndApplyAsync(Plan,new[] { Percent(0,0) });
        result.Success.Should().BeTrue(); _stored[Plan].Values.Should().OnlyContain(v => v.Value==0);
        progress.Verify(p => p.UpdateDetailedProgress(It.Is<TaskProgressDetail>(d => d.TerminalOutput != null && d.Progress == 100)),Times.AtLeastOnce);
        _native.Values.Clear();
        var reopened = new PowerProfileService(_preferences.Object,_native,_query.Object,_hardware.Object,Mock.Of<ILogService>());
        (await reopened.ApplySavedAsync(Plan)).Success.Should().BeTrue();
        _native.Values.Values.Should().OnlyContain(v => v==0);
    }

    [Fact]
    public async Task ZeroIsVerifiedAfterActivationWhenReadsAreDeferred()
    {
        _native.DeferredWrites = new();
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent(0, 0) });
        result.Success.Should().BeTrue(result.Error);
        _native.Activations.Should().Be(1);
        _native.Writes.Should().HaveCount(2);
        _native.Values.Values.Should().OnlyContain(value => value == 0);
    }

    [Theory]
    [InlineData(1, true)]
    [InlineData(2, false)]
    public async Task ZeroIsRetriedOnceAndTheDesiredValueIsKeptIfWindowsReturnsFive(int overrides, bool success)
    {
        _native.ResetZerosOnActivation = overrides;
        var result = await _service.SaveAndApplyAsync(Plan, new[] { Percent(0, 0) });
        result.Success.Should().Be(success);
        result.Saved.Should().BeTrue();
        _stored[Plan].Values.Should().OnlyContain(entry => entry.Value == 0);
        _native.Writes.Count(write => write.Value == 0).Should().Be(4);
        if (!success)
        {
            result.Error.Should().Contain("0%").And.Contain("5%");
            _native.Values.Values.Should().OnlyContain(value => value == 5);
        }
    }

    private sealed class FakePower : IPowerValueOperations
    {
        public Guid Active = Guid.NewGuid();
        public readonly Dictionary<(Guid Setting,bool Ac),uint> Values = new();
        public readonly List<(Guid Scheme,bool Ac,uint Value)> Writes = new();
        public bool IgnoreWrites,FailNextDcWrite,OverrideOnActivation,ChangeActiveAfterWrite;
        public Dictionary<(Guid Setting, bool Ac), uint>? DeferredWrites;
        public int ResetZerosOnActivation;
        public uint ReadError; public int Activations;
        public uint GetActiveScheme(out Guid scheme) { scheme = Active; return 0; }
        public uint Read(Guid scheme,Guid subgroup,Guid setting,bool ac,out uint value) { value=Values.GetValueOrDefault((setting,ac),5u);return ReadError; }
        public uint Write(Guid scheme,Guid subgroup,Guid setting,bool ac,uint value)
        {
            Writes.Add((scheme,ac,value));
            if (!ac && FailNextDcWrite) { FailNextDcWrite=false;return 5; }
            if (!IgnoreWrites) (DeferredWrites ?? Values)[(setting,ac)]=value;
            if (ChangeActiveAfterWrite && Writes.Count==1) Active=Guid.NewGuid();
            return 0;
        }
        public uint Activate(Guid scheme)
        {
            Activations++;
            if (DeferredWrites != null)
            {
                foreach (var (key, value) in DeferredWrites) Values[key] = value;
                DeferredWrites.Clear();
            }
            if (ResetZerosOnActivation > 0)
            {
                ResetZerosOnActivation--;
                foreach (var key in Values.Where(entry => entry.Value == 0).Select(entry => entry.Key).ToArray())
                    Values[key] = 5;
            }
            if (OverrideOnActivation && Values.Count>0) Values[Values.Keys.First()] = 99;
            return 0;
        }
    }
}
