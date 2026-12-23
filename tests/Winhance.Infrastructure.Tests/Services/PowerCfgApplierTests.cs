using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class PowerCfgApplierTests
{
    private readonly FakePower _native = new();
    private readonly Mock<IHardwareDetectionService> _hardware = new();
    private readonly Mock<IPowerSettingsQueryService> _query = new();
    private PowerCfgApplier Create(bool battery = true)
    {
        _hardware.Setup(h => h.HasBatteryAsync()).ReturnsAsync(battery);
        return new(_query.Object, _hardware.Object, Mock.Of<IComboBoxResolver>(), Mock.Of<ILogService>(), _native);
    }
    private static SettingDefinition Setting(PowerModeSupport mode = PowerModeSupport.Separate, string? units = null) => new()
    {
        Id = "test-power", Name = "Test", Description = "Test", InputType = InputType.NumericRange,
        PowerCfgSettings = new[] { new PowerCfgSetting {
            SubgroupGuid = "238c9fa8-0aad-41ed-83f4-97be242c8f20", SettingGuid = "29f6c1db-86da-48c5-9fdb-f2b67b1f44da",
            PowerModeSupport = mode, Units = units,
            RecommendedValueAC = null, RecommendedValueDC = null, DefaultValueAC = null, DefaultValueDC = null } }
    };
    private static Dictionary<string, object?> Values(int ac = 10, int dc = 20) => new() { ["ACValue"] = ac, ["DCValue"] = dc };

    [Fact] public async Task VerifiedWrite_PreservesTargetAndIndependentValues()
    {
        var result = await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values());
        result.Success.Should().BeTrue(); _native.Ac.Should().Be(10); _native.Dc.Should().Be(20);
        _native.Targets.Should().OnlyContain(g => g == _native.Scheme); _native.Activations.Should().Be(1);
        _query.Verify(q => q.InvalidateCache(), Times.Once);
    }
    [Theory] [InlineData("ACValue")] [InlineData("DCValue")]
    public async Task MissingSource_RejectsBeforeAnyWrite(string missing)
    {
        var values = Values(); values.Remove(missing);
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, values)).Success.Should().BeFalse();
        _native.Targets.Should().BeEmpty();
    }
    [Fact] public async Task GetSchemeFailure_IsNotSuccess()
    { _native.GetError = 5; (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse(); _native.Targets.Should().BeEmpty(); }
    [Fact] public async Task ReadFailure_RejectsBeforeAnyWrite()
    { _native.ReadError = 5; (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse(); _native.Targets.Should().BeEmpty(); }
    [Fact] public async Task SecondWriteFailure_RollsBackFirstSource()
    {
        _native.FailDc = true;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse();
        _native.Ac.Should().Be(5); _native.Dc.Should().Be(6);
    }
    [Fact] public async Task ReadBackMismatch_IsNotSuccess()
    { _native.IgnoreWrites = true; (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse(); }
    [Fact] public async Task ActivationFailure_RollsBackBothSources()
    {
        _native.ActivateError = 5;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse();
        _native.Ac.Should().Be(5); _native.Dc.Should().Be(6);
    }
    [Fact] public async Task SchemeChangesBeforeWrite_DoesNotWriteEitherScheme()
    {
        _native.ChangeScheme = true;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse();
        _native.Targets.Should().BeEmpty();
    }
    [Fact] public async Task NoBattery_PreservesDc()
    { (await Create(false).ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeTrue(); _native.Ac.Should().Be(10); _native.Dc.Should().Be(6); }
    [Fact] public async Task NoChange_DoesNotWriteOrReactivate()
    { (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values(5,6))).Success.Should().BeTrue(); _native.Targets.Should().BeEmpty(); _native.Activations.Should().Be(0); }
    [Fact] public async Task NegativeValue_RejectsBeforeWrite()
    { (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values(-1,6))).Success.Should().BeFalse(); _native.Targets.Should().BeEmpty(); }
    [Theory] [InlineData("minutes", 2, 120)] [InlineData("hours", 2, 7200)] [InlineData("milliseconds", 1000, 1000)]
    public async Task UnitConversion_UsesExpectedNativeValue(string units, int requested, uint expected)
    { (await Create().ApplyPowerCfgSettingsAsync(Setting(PowerModeSupport.Both, units), true, requested)).Success.Should().BeTrue(); _native.Ac.Should().Be(expected); }
    [Fact] public async Task UnitOverflow_IsNotWritten()
    { (await Create().ApplyPowerCfgSettingsAsync(Setting(PowerModeSupport.Both,"hours"), true, int.MaxValue)).Success.Should().BeFalse(); _native.Targets.Should().BeEmpty(); }

    [Fact] public async Task CustomDcModeIsPreservedWhenAcSelectionChanges()
    {
        _hardware.Setup(h => h.HasBatteryAsync()).ReturnsAsync(true);
        var resolver = new Mock<IComboBoxResolver>();
        resolver.Setup(r => r.GetValueFromIndex(It.IsAny<SettingDefinition>(),1)).Returns(9);
        var applier = new PowerCfgApplier(_query.Object,_hardware.Object,resolver.Object,Mock.Of<ILogService>(),_native);
        var setting = Setting() with { InputType=InputType.Selection };
        var custom = Winhance.Core.Features.Common.Constants.ComboBoxConstants.CustomStateIndex;
        var result = await applier.ApplyPowerCfgSettingsAsync(setting,true,Values(1,custom));
        result.Success.Should().BeTrue(); _native.Ac.Should().Be(9); _native.Dc.Should().Be(6);
    }
    [Fact] public async Task CustomSingleSelectionNeverWritesZeroOverAnUnknownMode()
    {
        var custom = Winhance.Core.Features.Common.Constants.ComboBoxConstants.CustomStateIndex;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(PowerModeSupport.Both) with { InputType=InputType.Selection },true,custom))
            .Success.Should().BeTrue();
        _native.Targets.Should().BeEmpty(); _native.Ac.Should().Be(5); _native.Dc.Should().Be(6);
    }

    [Fact]
    public async Task ZeroVisibleOnlyAfterActivationIsAccepted()
    {
        _native.Delayed = true;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values(0, 6))).Success.Should().BeTrue();
        _native.Ac.Should().Be(0);
        _native.Activations.Should().Be(1);
    }

    [Fact]
    public async Task ErrorAfterMutatingBatteryValueRestoresBothSources()
    {
        _native.LateError = true;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse();
        _native.Ac.Should().Be(5);
        _native.Dc.Should().Be(6);
    }

    [Fact]
    public async Task SwitchAfterActivationDoesNotReactivateOldPlan()
    {
        _native.SwitchAfterActivation = true;
        (await Create().ApplyPowerCfgSettingsAsync(Setting(), true, Values())).Success.Should().BeFalse();
        _native.Activations.Should().Be(1);
        _native.Ac.Should().Be(5);
        _native.Dc.Should().Be(6);
    }

    private sealed class FakePower : IPowerValueOperations
    {
        public Guid Scheme = Guid.NewGuid(); public uint Ac = 5, Dc = 6;
        public bool Delayed, LateError, SwitchAfterActivation;
        public uint GetError, ReadError, ActivateError; public bool FailDc, IgnoreWrites, ChangeScheme;
        public int Activations, Gets; public List<Guid> Targets = new();
        public uint GetActiveScheme(out Guid scheme) { scheme = (SwitchAfterActivation && Activations > 0) || (ChangeScheme && Gets++ > 0) ? Guid.NewGuid() : Scheme; return GetError; }
        public uint Read(Guid scheme, Guid subgroup, Guid setting, bool ac, out uint value) { value = ac ? (Delayed && Activations == 0 ? 5u : Ac) : Dc; return ReadError; }
        public uint Write(Guid scheme, Guid subgroup, Guid setting, bool ac, uint value)
        { Targets.Add(scheme); if (!ac && FailDc) return 5; if (!IgnoreWrites) { if (ac) Ac = value; else Dc = value; } return !ac && LateError && value == 20 ? 5u : 0u; }
        public uint Activate(Guid scheme) { Activations++; return ActivateError; }
    }
}
