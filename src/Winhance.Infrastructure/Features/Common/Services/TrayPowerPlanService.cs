using Winhance.Core.Features.Common.Events;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

/// <summary>Three explicit GUID shortcuts. Only explicitly saved profiles may reapply scheme values.</summary>
public sealed class TrayPowerPlanService(
    IPowerSettingsQueryService query,
    IUserPreferencesService preferences,
    IPowerValueOperations native,
    ITaskProgressService progress,
    IEventBus events,
    IChangeHistoryService history,
    ILocalizationService localization,
    IPowerProfileService? powerProfiles = null) : ITrayPowerPlanService
{
    public const string PreferenceKey = "TrayPowerPlanGuids";
    public const string LastSelectionKey = "LastSelectedPowerPlanGuid";
    public const string RestoreEnabledKey = "RestorePowerPlanOnLogon";
    private readonly SemaphoreSlim _gate = new(1, 1);

    public async Task<IReadOnlyList<PowerPlan>> GetAvailablePlansAsync()
    {
        query.InvalidateCache();
        return await query.GetAvailablePowerPlansAsync().ConfigureAwait(false);
    }

    public async Task<IReadOnlyList<TrayPowerPlan>> GetMenuAsync()
    {
        var configured = await preferences.GetPreferenceAsync(PreferenceKey, Array.Empty<string>()).ConfigureAwait(false);
        var plans = await GetAvailablePlansAsync().ConfigureAwait(false);
        var activeKnown = native.GetActiveScheme(out var active) == 0;
        return Enumerable.Range(0, 3).Select(slot =>
        {
            var guid = slot < configured.Length ? configured[slot] : "";
            var plan = plans.FirstOrDefault(p => string.Equals(p.Guid, guid, StringComparison.OrdinalIgnoreCase));
            return new TrayPowerPlan(slot, guid,
                plan?.Name ?? localization.GetString(string.IsNullOrEmpty(guid) ? "TrayPower_Unconfigured" : "TrayPower_Unavailable", slot + 1),
                plan != null && !progress.IsTaskRunning,
                activeKnown && Guid.TryParse(guid, out var parsed) && parsed == active);
        }).ToArray();
    }

    public async Task<OperationResult> SaveShortcutsAsync(IReadOnlyList<string> schemeGuids)
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        try
        {
            if (schemeGuids.Count != 3)
                return OperationResult.Failed(localization.GetString("TrayPower_SelectThree"));

            var slots = new string[3];
            var requested = new HashSet<Guid>();
            for (int i = 0; i < slots.Length; i++)
            {
                if (string.IsNullOrEmpty(schemeGuids[i]))
                {
                    slots[i] = string.Empty;
                    continue;
                }
                if (!Guid.TryParse(schemeGuids[i], out var guid) || !requested.Add(guid))
                    return OperationResult.Failed(localization.GetString("TrayPower_SelectThree"));
                slots[i] = guid.ToString();
            }

            var installed = await GetAvailablePlansAsync().ConfigureAwait(false);
            if (requested.Any(g => !installed.Any(p => Guid.TryParse(p.Guid, out var parsed) && parsed == g)))
                return OperationResult.Failed(localization.GetString("TrayPower_Missing"));
            return await preferences.SetPreferenceAsync(PreferenceKey, slots).ConfigureAwait(false);
        }
        finally { _gate.Release(); }
    }

    public async Task<OperationResult> ActivateAsync(string schemeGuid)
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        try { return await ActivateCoreAsync(schemeGuid, remember: true).ConfigureAwait(false); }
        finally { _gate.Release(); }
    }

    public async Task<OperationResult> RememberSelectionAsync(string schemeGuid)
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        try { return await RememberCoreAsync(schemeGuid).ConfigureAwait(false); }
        catch (Exception ex) { return OperationResult.Failed(ex.Message, ex); }
        finally { _gate.Release(); }
    }

    private async Task<OperationResult> RememberCoreAsync(string schemeGuid)
    {
        var configured = await preferences.GetPreferenceAsync(PreferenceKey, Array.Empty<string>()).ConfigureAwait(false);
        if (!Guid.TryParse(schemeGuid, out var requested) ||
            !configured.Any(g => Guid.TryParse(g, out var parsed) && parsed == requested))
            return OperationResult.Succeeded(); // Only the user's three assigned plans are remembered.
        if (native.GetActiveScheme(out var actual) != 0 || actual != requested)
            return OperationResult.Failed(localization.GetString("TrayPower_VerificationFailed"));
        var saved = await preferences.SetPreferenceAsync(LastSelectionKey, requested.ToString()).ConfigureAwait(false);
        return saved.Success ? saved : OperationResult.Failed(localization.GetString("TrayPower_SaveLastFailed"));
    }

    public async Task<OperationResult> RestoreLastSelectionAsync()
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        try
        {
            if (!await preferences.GetPreferenceAsync(RestoreEnabledKey, true).ConfigureAwait(false))
                return OperationResult.Succeeded();
            var last = await preferences.GetPreferenceAsync(LastSelectionKey, "").ConfigureAwait(false);
            if (string.IsNullOrWhiteSpace(last)) return OperationResult.Succeeded();
            // Revalidate both assignment and existence; never import or substitute another scheme.
            return await ActivateCoreAsync(last, remember: false).ConfigureAwait(false);
        }
        catch (Exception ex) { return OperationResult.Failed(ex.Message, ex); }
        finally { _gate.Release(); }
    }

    private async Task<OperationResult> FinishSelectionAsync(string guid, string name)
    {
        var remembered = await RememberCoreAsync(guid).ConfigureAwait(false);
        if (powerProfiles == null) return remembered;
        var profile = await powerProfiles.ApplySavedAsync(guid).ConfigureAwait(false);
        if (profile.Saved)
            events.Publish(new PowerPlanChangedEvent { NewPlanGuid = guid, NewPlanName = name });
        if (!profile.Success) return OperationResult.Failed($"Saved power values could not be applied: {profile.Error}");
        return remembered;
    }

    private async Task<OperationResult> ActivateCoreAsync(string schemeGuid, bool remember)
    {
        try
        {
            if (progress.IsTaskRunning)
                return OperationResult.Failed(localization.GetString("TrayPower_Busy"));
            if (!Guid.TryParse(schemeGuid, out var requested))
                return OperationResult.Failed(localization.GetString("TrayPower_Missing"));
            var configured = await preferences.GetPreferenceAsync(PreferenceKey, Array.Empty<string>()).ConfigureAwait(false);
            if (!configured.Any(g => Guid.TryParse(g, out var parsed) && parsed == requested))
                return OperationResult.Failed(localization.GetString("TrayPower_Missing"));
            var installed = await GetAvailablePlansAsync().ConfigureAwait(false);
            var target = installed.FirstOrDefault(p => Guid.TryParse(p.Guid, out var parsed) && parsed == requested);
            if (target == null) return OperationResult.Failed(localization.GetString("TrayPower_Missing"));
            if (native.GetActiveScheme(out var previous) != 0)
                return OperationResult.Failed(localization.GetString("TrayPower_VerificationFailed"));
            if (previous == requested)
            {
                return remember ? await FinishSelectionAsync(schemeGuid, target.Name).ConfigureAwait(false) : OperationResult.Succeeded();
            }
            if (progress.IsTaskRunning)
                return OperationResult.Failed(localization.GetString("TrayPower_Busy"));
            var code = native.Activate(requested);
            query.InvalidateCache();
            if (code != 0)
                return OperationResult.Failed(localization.GetString("TrayPower_ActivationFailed", code));
            if (native.GetActiveScheme(out var actual) != 0 || actual != requested)
                return OperationResult.Failed(localization.GetString("TrayPower_VerificationFailed"));
            history.LogSettingChange(localization.GetString("TrayPower_Title"), null,
                installed.FirstOrDefault(p => Guid.TryParse(p.Guid, out var parsed) && parsed == previous)?.Name ?? previous.ToString(), target.Name);
            events.Publish(new PowerPlanChangedEvent { PreviousPlanGuid = previous.ToString(), NewPlanGuid = requested.ToString(), NewPlanName = target.Name });
            return remember ? await FinishSelectionAsync(schemeGuid, target.Name).ConfigureAwait(false) : OperationResult.Succeeded();
        }
        catch (Exception ex) { return OperationResult.Failed(ex.Message, ex); }
    }
}
