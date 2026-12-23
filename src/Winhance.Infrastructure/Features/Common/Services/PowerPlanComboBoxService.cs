using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

public class PowerPlanComboBoxService(
    IPowerSettingsQueryService powerSettingsQueryService,
    ILogService logService) : IPowerPlanComboBoxService
{

    public async Task<ComboBoxSetupResult> SetupPowerPlanComboBoxAsync(SettingDefinition setting, object? currentValue)
    {
        logService.Log(LogLevel.Info, $"[PowerPlanComboBoxService] Setting up PowerPlan ComboBox for '{setting.Id}'");

        var result = new ComboBoxSetupResult();

        try
        {
            var options = await GetPowerPlanOptionsAsync().ConfigureAwait(false);
            var currentIndex = await GetCurrentPowerPlanIndexAsync(options).ConfigureAwait(false);

            foreach (var option in options)
            {
                result.Options.Add(new ComboBoxDisplayOption(
                    option.DisplayName,
                    option.Index,
                    option.ExistsOnSystem ? "Installed on system" : "Not installed",
                    option));
            }

            result.SelectedValue = currentIndex;
            result.Success = true;

            logService.Log(LogLevel.Info, $"[PowerPlanComboBoxService] Setup successful for '{setting.Id}', {result.Options.Count} options, selected: {currentIndex}");
            return result;
        }
        catch (Exception ex)
        {
            result.ErrorMessage = $"Error setting up PowerPlan ComboBox: {ex.Message}";
            logService.Log(LogLevel.Error, result.ErrorMessage);
            return result;
        }
    }

    public async Task<List<PowerPlanComboBoxOption>> GetPowerPlanOptionsAsync()
    {
        var systemPlans = await powerSettingsQueryService.GetAvailablePowerPlansAsync().ConfigureAwait(false);
        // Selection lists describe installed schemes only. Templates must not become selectable plans.
        // Preserve Windows/custom names and keep different GUIDs even when names coincide.
        var options = systemPlans
            .GroupBy(plan => plan.Guid, StringComparer.OrdinalIgnoreCase)
            .Select(group => group.First())
            .Select(plan => new PowerPlanComboBoxOption
            {
                DisplayName = Utilities.PowerPlanHelper.CleanPlanName(plan.Name),
                PredefinedPlan = PowerPlanDefinitions.BuiltInPowerPlans.FirstOrDefault(predefined =>
                    string.Equals(predefined.Guid, plan.Guid, StringComparison.OrdinalIgnoreCase)),
                SystemPlan = plan,
                ExistsOnSystem = true,
                IsActive = plan.IsActive
            })
            .OrderBy(option => option.DisplayName)
            .ThenBy(option => option.SystemPlan!.Guid, StringComparer.OrdinalIgnoreCase)
            .Select((option, index) => option with { Index = index })
            .ToList();
        logService.Log(LogLevel.Info, $"[PowerPlanComboBoxService] Loaded {options.Count} installed power plans");
        return options;
    }

    private async Task<int> GetCurrentPowerPlanIndexAsync(List<PowerPlanComboBoxOption> options)
    {
        try
        {
            var activePlan = await powerSettingsQueryService.GetActivePowerPlanAsync().ConfigureAwait(false);
            if (activePlan == null) return 0;

            for (int i = 0; i < options.Count; i++)
            {
                if (options[i].ExistsOnSystem && options[i].SystemPlan != null)
                {
                    if (string.Equals(options[i].SystemPlan!.Guid, activePlan.Guid, StringComparison.OrdinalIgnoreCase))
                    {
                        logService.Log(LogLevel.Info, $"Found active plan at index {i}: {activePlan.Name} ({activePlan.Guid})");
                        return i;
                    }
                }
            }

            logService.Log(LogLevel.Warning, $"Active plan not found in options: {activePlan.Name} ({activePlan.Guid})");
            return 0;
        }
        catch (Exception ex)
        {
            logService.Log(LogLevel.Error, $"Error determining active plan index: {ex.Message}");
            return 0;
        }
    }

    public void InvalidateCache()
    {
        powerSettingsQueryService.InvalidateCache();
    }

    public async Task<int> ResolveIndexFromRawValuesAsync(SettingDefinition setting, Dictionary<string, object?> rawValues)
    {
        try
        {
            var options = await GetPowerPlanOptionsAsync().ConfigureAwait(false);

            // 1. Try to match by GUID (Best, independent of language)
            if (rawValues.TryGetValue("ActivePowerPlanGuid", out var activeGuidObj) && activeGuidObj != null)
            {
                var activeGuid = activeGuidObj.ToString();
                for (int i = 0; i < options.Count; i++)
                {
                    var opt = options[i];
                    var optGuid = opt.SystemPlan?.Guid ?? opt.PredefinedPlan?.Guid;

                    if (!string.IsNullOrEmpty(optGuid) && 
                        string.Equals(optGuid, activeGuid, StringComparison.OrdinalIgnoreCase))
                    {
                        return i;
                    }
                }
            }

            // 2. Fallback: Match by Name (Legacy/Unreliable if localized)
            if (rawValues.TryGetValue("ActivePowerPlan", out var activePlanName) && activePlanName != null)
            {
                var activeNameStr = activePlanName.ToString();

                for (int i = 0; i < options.Count; i++)
                {
                    // Check against DisplayName (LocalizationKey) or SystemPlan.Name
                    var displayMatch = string.Equals(Utilities.PowerPlanHelper.CleanPlanName(options[i].DisplayName), activeNameStr, StringComparison.OrdinalIgnoreCase);
                    var systemMatch = options[i].SystemPlan != null && 
                                    string.Equals(Utilities.PowerPlanHelper.CleanPlanName(options[i].SystemPlan!.Name), activeNameStr, StringComparison.OrdinalIgnoreCase);

                    if (displayMatch || systemMatch)
                    {
                        return i;
                    }
                }
            }

            return 0;
        }
        catch (Exception ex)
        {
            logService.Log(LogLevel.Warning, $"Failed to resolve power plan index from raw values: {ex.Message}");
            return 0;
        }
    }

    public async Task<PowerPlanResolutionResult> ResolvePowerPlanByIndexAsync(int index)
    {
        try
        {
            logService.Log(LogLevel.Info, $"[PowerPlanComboBoxService] Resolving power plan index {index} to GUID");

            var options = await GetPowerPlanOptionsAsync().ConfigureAwait(false);

            if (index < 0 || index >= options.Count)
            {
                var errorMsg = $"Invalid power plan index: {index} (available: 0-{options.Count - 1})";
                logService.Log(LogLevel.Error, $"[PowerPlanComboBoxService] {errorMsg}");
                return new PowerPlanResolutionResult { Success = false, ErrorMessage = errorMsg };
            }

            var selectedOption = options[index];
            var powerPlanGuid = selectedOption.SystemPlan?.Guid ?? selectedOption.PredefinedPlan?.Guid;

            if (string.IsNullOrEmpty(powerPlanGuid))
            {
                var errorMsg = $"Could not resolve GUID for power plan at index {index}";
                logService.Log(LogLevel.Error, $"[PowerPlanComboBoxService] {errorMsg}");
                return new PowerPlanResolutionResult { Success = false, ErrorMessage = errorMsg };
            }

            logService.Log(LogLevel.Info, $"[PowerPlanComboBoxService] Resolved index {index} to: {selectedOption.DisplayName} ({powerPlanGuid})");

            return new PowerPlanResolutionResult
            {
                Success = true,
                Guid = powerPlanGuid,
                DisplayName = selectedOption.DisplayName
            };
        }
        catch (Exception ex)
        {
            logService.Log(LogLevel.Error, $"[PowerPlanComboBoxService] Error resolving power plan index {index}: {ex.Message}");
            return new PowerPlanResolutionResult { Success = false, ErrorMessage = ex.Message };
        }
    }
}
