using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Events;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public sealed class TrayPowerPlanServiceTests
{
    private readonly Mock<IPowerSettingsQueryService> _query = new();
    private readonly Mock<IUserPreferencesService> _preferences = new();
    private readonly Mock<ITaskProgressService> _progress = new();
    private readonly Mock<IEventBus> _events = new();
    private readonly Mock<IChangeHistoryService> _history = new();
    private readonly Mock<ILocalizationService> _localization = new();
    private readonly FakePower _native = new();
    private readonly Mock<IPowerProfileService> _profiles = new();
    private readonly List<PowerPlan> _installed;
    private string[] _configured;
    private readonly TrayPowerPlanService _service;

    public TrayPowerPlanServiceTests()
    {
        _installed = Enumerable.Range(0,3).Select(i => new PowerPlan { Guid = Guid.NewGuid().ToString(), Name = "My custom plan " + i }).ToList();
        _configured = _installed.Select(p => p.Guid).ToArray();
        _native.Active = Guid.Parse(_configured[0]);
        _query.Setup(q => q.GetAvailablePowerPlansAsync()).ReturnsAsync(() => _installed.ToList());
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.PreferenceKey, It.IsAny<string[]>())).ReturnsAsync(() => _configured);
        _preferences.Setup(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey, It.IsAny<string[]>())).ReturnsAsync(OperationResult.Succeeded());
        _localization.Setup(l => l.GetString(It.IsAny<string>())).Returns((string key) => key);
        _localization.Setup(l => l.GetString(It.IsAny<string>(), It.IsAny<object[]>())).Returns((string key, object[] args) => key);
        _preferences.Setup(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>())).ReturnsAsync(OperationResult.Succeeded());
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.RestoreEnabledKey, true)).ReturnsAsync(true);
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync("");
        _profiles.Setup(p => p.ApplySavedAsync(It.IsAny<string>())).ReturnsAsync(new PowerProfileResult(true,false,0));
        _service = new(_query.Object, _preferences.Object, _native, _progress.Object, _events.Object, _history.Object, _localization.Object,_profiles.Object);
    }

    [Fact] public async Task SaveThreeCustomGuids_PersistsTheirOrderWithoutActivatingOrEditingPlans()
    {
        var selected = _configured.Reverse().ToArray();
        (await _service.SaveShortcutsAsync(selected)).Success.Should().BeTrue();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey,
            It.Is<string[]>(saved => saved.SequenceEqual(selected))), Times.Once);
        _native.Activations.Should().BeEmpty(); _native.Writes.Should().Be(0);
    }
    [Fact]
    public async Task SaveTwoInstalledPlans_PreservesAnEmptyThirdShortcut()
    {
        _installed.RemoveAt(2);
        var selected = new[] { _configured[0], _configured[1], "" };
        (await _service.SaveShortcutsAsync(selected)).Success.Should().BeTrue();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey,
            It.Is<string[]>(saved => saved.SequenceEqual(selected))), Times.Once);
        _native.Activations.Should().BeEmpty();
    }

    [Theory] [InlineData(0)] [InlineData(2)] [InlineData(4)]
    public async Task IncorrectNumberOfShortcuts_IsNotSaved(int count)
    {
        (await _service.SaveShortcutsAsync(Enumerable.Repeat(_configured[0], count).ToArray())).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey, It.IsAny<string[]>()), Times.Never);
    }
    [Fact] public async Task DuplicateGuids_AreNotSaved()
    {
        (await _service.SaveShortcutsAsync(new[] { _configured[0], _configured[0].ToUpperInvariant(), _configured[2] })).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey, It.IsAny<string[]>()), Times.Never);
    }
    [Fact] public async Task UninstalledPlan_CannotBeAssigned()
    {
        (await _service.SaveShortcutsAsync(new[] { _configured[0], _configured[1], Guid.NewGuid().ToString() })).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task PersistenceFailure_IsReturned()
    {
        _preferences.Setup(p => p.SetPreferenceAsync(TrayPowerPlanService.PreferenceKey, It.IsAny<string[]>())).ReturnsAsync(OperationResult.Failed("Disk unavailable"));
        (await _service.SaveShortcutsAsync(_configured)).Success.Should().BeFalse();
    }
    [Fact] public async Task Menu_FollowsConfiguredOrderAndUsesGuidEvenWhenNamesMatch()
    {
        _configured = _configured.Reverse().ToArray();
        _installed[1] = _installed[1] with { Name = _installed[0].Name };
        var menu = await _service.GetMenuAsync();
        menu.Should().HaveCount(3);
        menu.Select(m => m.Guid).Should().Equal(_configured);
        menu.Single(m => m.IsActive).Guid.Should().Be(_native.Active.ToString());
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task MenuWithoutConfiguration_HasThreeDisabledSlotsAndDoesNotChooseDefaults()
    {
        _configured = Array.Empty<string>();
        var menu = await _service.GetMenuAsync();
        menu.Should().HaveCount(3); menu.Should().OnlyContain(m => !m.IsAvailable && !m.IsActive);
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task DeletedPlan_DisablesItsSlot()
    {
        _installed.RemoveAt(1);
        (await _service.GetMenuAsync())[1].IsAvailable.Should().BeFalse();
        (await _service.ActivateAsync(_configured[1])).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task RenamedPlan_UsesItsCurrentName()
    {
        _installed[1] = _installed[1] with { Name = "Renamed personal scheme" };
        (await _service.GetMenuAsync())[1].Name.Should().Be("Renamed personal scheme");
    }
    [Fact] public async Task Activation_VerifiesNativeStateAndNeverWritesAcDcOrAppliesRecommendations()
    {
        var requested = Guid.Parse(_configured[2]);
        (await _service.ActivateAsync(requested.ToString())).Success.Should().BeTrue();
        _native.Activations.Should().Equal(requested); _native.Active.Should().Be(requested); _native.Writes.Should().Be(0);
        _events.Verify(e => e.Publish(It.Is<PowerPlanChangedEvent>(changed => changed.NewPlanGuid == requested.ToString())), Times.Once);
        _history.Verify(h => h.LogSettingChange(It.IsAny<string>(), null, _installed[0].Name, _installed[2].Name), Times.Once);
    }
    [Fact] public async Task SelectingActivePlan_DoesNotReactivateOrPublishChange()
    {
        (await _service.ActivateAsync(_configured[0])).Success.Should().BeTrue();
        _native.Activations.Should().BeEmpty(); _events.VerifyNoOtherCalls(); _history.VerifyNoOtherCalls();
    }
    [Fact] public async Task NativeActivationFailure_IsNotReportedAsSuccess()
    {
        _native.ActivateError = 5;
        (await _service.ActivateAsync(_configured[1])).Success.Should().BeFalse();
        _events.VerifyNoOtherCalls(); _history.VerifyNoOtherCalls();
    }
    [Fact] public async Task ReadBackMismatch_IsNotReportedAsSuccess()
    {
        _native.IgnoreActivation = true;
        (await _service.ActivateAsync(_configured[1])).Success.Should().BeFalse();
        _events.VerifyNoOtherCalls(); _history.VerifyNoOtherCalls();
    }
    [Fact] public async Task ActiveQueryFailure_DoesNotActivate()
    {
        _native.GetError = 5;
        (await _service.ActivateAsync(_configured[1])).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task OperationInProgress_DisablesMenuAndBlocksActivation()
    {
        _progress.Setup(p => p.IsTaskRunning).Returns(true);
        (await _service.GetMenuAsync()).Should().OnlyContain(p => !p.IsAvailable);
        (await _service.ActivateAsync(_configured[1])).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task ShortcutChangedAfterMenuOpened_RejectsTheStaleChoice()
    {
        var menu = await _service.GetMenuAsync();
        _configured = Array.Empty<string>();
        (await _service.ActivateAsync(menu[1].Guid)).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Theory] [InlineData(0)] [InlineData(2)]
    public async Task ExplicitChoiceIncludingAlreadyActive_IsRememberedAfterVerification(int index)
    {
        (await _service.ActivateAsync(_configured[index])).Success.Should().BeTrue();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, _configured[index]), Times.Once);
    }
    [Fact] public async Task ApplicationChoice_RemembersOnlyAnAssignedAndCurrentlyActivePlan()
    {
        (await _service.RememberSelectionAsync(_configured[0])).Success.Should().BeTrue();
        (await _service.RememberSelectionAsync(_configured[1])).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, _configured[0]), Times.Once);
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, _configured[1]), Times.Never);
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task UnassignedApplicationChoice_DoesNotReplaceRememberedPlan()
    {
        (await _service.RememberSelectionAsync(Guid.NewGuid().ToString())).Success.Should().BeTrue();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>()), Times.Never);
    }
    [Fact] public async Task FailedNativeActivation_DoesNotRememberFailedChoice()
    {
        _native.ActivateError = 5;
        (await _service.ActivateAsync(_configured[2])).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>()), Times.Never);
    }
    [Fact] public async Task FailedReadBack_DoesNotRememberFailedChoice()
    {
        _native.IgnoreActivation = true;
        (await _service.ActivateAsync(_configured[2])).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>()), Times.Never);
    }
    [Fact] public async Task RememberFailure_IsVisibleEvenThoughPlanIsAlreadyActive()
    {
        _preferences.Setup(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>())).ReturnsAsync(OperationResult.Failed("Disk unavailable"));
        var result = await _service.ActivateAsync(_configured[2]);
        result.Success.Should().BeFalse(); result.ErrorMessage.Should().Be("TrayPower_SaveLastFailed");
        _native.Active.Should().Be(Guid.Parse(_configured[2]));
    }
    [Fact] public async Task LogonRestore_ActivatesOnlyRememberedSchemeWithoutAcDcWritesOrRepersisting()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync(_configured[2]);
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeTrue();
        _native.Active.Should().Be(Guid.Parse(_configured[2]));
        _native.Writes.Should().Be(0);
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>()), Times.Never);
    }
    [Fact] public async Task DisabledRestoration_DoesNotActivateAnyPlan()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync(_configured[2]);
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.RestoreEnabledKey, true)).ReturnsAsync(false);
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeTrue();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task NoRememberedChoice_DoesNotInferOneFromTheActivePlanOrFirstShortcut()
    {
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeTrue();
        _native.Activations.Should().BeEmpty(); _query.Verify(q => q.GetAvailablePowerPlansAsync(), Times.Never);
    }
    [Fact] public async Task DeletedRememberedPlan_IsNotRecreatedOrReplaced()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync(_configured[2]);
        _installed.RemoveAt(2);
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task UnassignedRememberedPlan_IsNotRestored()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync(_configured[2]);
        _configured = _configured.Take(2).ToArray();
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeFalse();
        _native.Activations.Should().BeEmpty();
    }
    [Fact] public async Task RestoreFailure_DoesNotChangeRememberedChoice()
    {
        _preferences.Setup(p => p.GetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, "")).ReturnsAsync(_configured[2]);
        _native.ActivateError = 5;
        (await _service.RestoreLastSelectionAsync()).Success.Should().BeFalse();
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey, It.IsAny<string>()), Times.Never);
    }
    [Fact] public async Task TrayReappliesOnlyTheSelectedPlanAfterNativeActivation()
    {
        _profiles.Setup(p => p.ApplySavedAsync(_configured[2])).Returns<string>(guid =>
        {
            _native.Active.Should().Be(Guid.Parse(guid));
            return Task.FromResult(new PowerProfileResult(true,true,2));
        });
        (await _service.ActivateAsync(_configured[2])).Success.Should().BeTrue();
        _profiles.Verify(p => p.ApplySavedAsync(_configured[2]),Times.Once);
        _events.Verify(e => e.Publish(It.Is<PowerPlanChangedEvent>(changed => changed.NewPlanGuid == _configured[2])),Times.Exactly(2));
    }
    [Fact] public async Task TraySavedValueFailureRemembersTheActivatedPlanButReportsTheFailure()
    {
        _profiles.Setup(p => p.ApplySavedAsync(_configured[2])).ReturnsAsync(new PowerProfileResult(false,true,0,"Windows rejected a value"));
        var result=await _service.ActivateAsync(_configured[2]);
        result.Success.Should().BeFalse(); result.ErrorMessage.Should().Contain("Windows rejected");
        _preferences.Verify(p => p.SetPreferenceAsync(TrayPowerPlanService.LastSelectionKey,_configured[2]),Times.Once);
        _native.Active.Should().Be(Guid.Parse(_configured[2]));
    }

    private sealed class FakePower : IPowerValueOperations
    {
        public Guid Active;
        public uint ActivateError, GetError;
        public bool IgnoreActivation;
        public int Writes;
        public List<Guid> Activations = new();
        public uint GetActiveScheme(out Guid scheme) { scheme = Active; return GetError; }
        public uint Activate(Guid scheme) { Activations.Add(scheme); if (ActivateError == 0 && !IgnoreActivation) Active = scheme; return ActivateError; }
        public uint Read(Guid scheme, Guid subgroup, Guid setting, bool ac, out uint value) { value = 0; throw new InvalidOperationException("Tray must not read or edit AC/DC values."); }
        public uint Write(Guid scheme, Guid subgroup, Guid setting, bool ac, uint value) { Writes++; throw new InvalidOperationException("Tray must never edit AC/DC values."); }
    }
}
