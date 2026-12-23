using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
namespace Winhance.Infrastructure.Features.Optimize.Services;

public class UpdateService(
    ILogService logService,
    IWindowsRegistryService registryService,
    IProcessExecutor processExecutor,
    IPowerShellRunner powerShellRunner,
    IFileSystemService fileSystemService) : ISpecialSettingHandler
{
    public async Task<bool> TryApplySpecialSettingAsync(SettingDefinition setting, object value, bool additionalContext = false, ISettingApplicationService? settingApplicationService = null)
    {
        if (setting.Id == SettingIds.UpdatesPolicyMode && value is int index)
        {
            await ApplyUpdatesPolicyModeAsync(setting, index, settingApplicationService).ConfigureAwait(false);
            return true;
        }
        return false;
    }

    public async Task<Dictionary<string, Dictionary<string, object?>>> DiscoverSpecialSettingsAsync(IEnumerable<SettingDefinition> settings)
    {
        var results = new Dictionary<string, Dictionary<string, object?>>();

        var updatesSetting = settings.FirstOrDefault(s => s.Id == SettingIds.UpdatesPolicyMode);
        if (updatesSetting != null)
        {
            var currentIndex = await GetCurrentUpdatePolicyIndexAsync().ConfigureAwait(false);
            results[SettingIds.UpdatesPolicyMode] = new Dictionary<string, object?> { ["CurrentPolicyIndex"] = currentIndex };
        }

        return results;
    }

    public async Task ApplyUpdatesPolicyModeAsync(SettingDefinition setting, object value, ISettingApplicationService? settingApplicationService = null)
    {
        if (value is not int selectionIndex)
            throw new ArgumentException("Expected integer selection index");

        logService.Log(LogLevel.Info, $"[UpdateService] Applying updates-policy-mode with index: {selectionIndex}");

        switch (selectionIndex)
        {
            case 0:
                await ApplyNormalModeAsync(setting).ConfigureAwait(false);
                break;
            case 1:
                await ApplySecurityOnlyModeAsync(setting).ConfigureAwait(false);
                break;
            case 2:
                await ApplyPausedModeAsync(setting, settingApplicationService).ConfigureAwait(false);
                break;
            case 3:
                await ApplyDisabledModeAsync(setting, settingApplicationService).ConfigureAwait(false);
                break;
            default:
                throw new ArgumentException($"Invalid selection index: {selectionIndex}");
        }

        logService.Log(LogLevel.Info, $"[UpdateService] Successfully applied updates-policy-mode index {selectionIndex}");
    }

    private async Task ApplyNormalModeAsync(SettingDefinition setting)
    {
        await RestoreCriticalDllsAsync().ConfigureAwait(false);
        await EnableUpdateServicesAsync().ConfigureAwait(false);
        await EnableUpdateTasksAsync().ConfigureAwait(false);
        ApplyRegistrySettingsForIndex(setting, 0);
    }

    private async Task ApplySecurityOnlyModeAsync(SettingDefinition setting)
    {
        await RestoreCriticalDllsAsync().ConfigureAwait(false);
        await EnableUpdateServicesAsync().ConfigureAwait(false);
        ApplyRegistrySettingsForIndex(setting, 1);
    }

    // Based on work by Aetherinox: https://github.com/Aetherinox/pause-windows-updates/blob/main/windows-updates-pause.reg
    private async Task ApplyPausedModeAsync(SettingDefinition setting, ISettingApplicationService? settingApplicationService)
    {
        await RestoreCriticalDllsAsync().ConfigureAwait(false);
        await SetUpdateServicesManualAsync().ConfigureAwait(false);
        ApplyRegistrySettingsForIndex(setting, 2);
    }

    private Task ApplyDisabledModeAsync(SettingDefinition setting, ISettingApplicationService? settingApplicationService)
    {
        // Fail before changing services, tasks, registry, ACLs or protected files.
        throw new NotSupportedException("Disabling Windows Update by modifying protected components is no longer supported. Use Windows Update pause or a supported policy instead.");
    }

    private async Task<(bool Success, string Output, string Error)> RunCommandAsync(string command)
    {
        try
        {
            var result = await processExecutor.ExecuteAsync(
                "cmd.exe",
                $"/c chcp 65001 && {command}").ConfigureAwait(false);

            if (!result.Succeeded)
                throw new InvalidOperationException($"Update command failed: {command}. {result.StandardError}");
            return (true, result.StandardOutput, result.StandardError);
        }
        catch (Exception ex)
        {
            throw new InvalidOperationException($"Update command failed: {command}", ex);
        }
    }

    private async Task DisableUpdateServicesAsync()
    {
        var services = new[] { "wuauserv", "UsoSvc", "WaaSMedicSvc" };

        foreach (var service in services)
        {
            try
            {
                await RunCommandAsync($"net stop {service}").ConfigureAwait(false);
                await RunCommandAsync($"sc config {service} start= disabled").ConfigureAwait(false);
                await RunCommandAsync($"sc failure {service} reset= 0 actions= \"\"").ConfigureAwait(false);
                logService.Log(LogLevel.Info, $"Disabled service: {service}");
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to disable {service}: {ex.Message}");
                throw;
            }
        }
    }

    private async Task EnableUpdateServicesAsync()
    {
        var services = new[]
        {
            ("wuauserv", "auto"),
            ("UsoSvc", "auto"),
            ("WaaSMedicSvc", "demand")
        };

        foreach (var (service, startType) in services)
        {
            try
            {
                await RunCommandAsync($"sc config {service} start= {startType}").ConfigureAwait(false);
                await RunCommandAsync($"net start {service}").ConfigureAwait(false);
                logService.Log(LogLevel.Info, $"Enabled service: {service}");
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to enable {service}: {ex.Message}");
                throw;
            }
        }
    }

    private async Task SetUpdateServicesManualAsync()
    {
        var services = new[] { "wuauserv", "UsoSvc", "WaaSMedicSvc" };

        foreach (var service in services)
        {
            try
            {
                await RunCommandAsync($"sc config {service} start= demand").ConfigureAwait(false);
                logService.Log(LogLevel.Info, $"Set {service} to manual");
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to set {service} to manual: {ex.Message}");
                throw;
            }
        }
    }

    private async Task DisableUpdateTasksAsync()
    {
        var folderPaths = new[]
        {
            @"\Microsoft\Windows\InstallService\",
            @"\Microsoft\Windows\UpdateOrchestrator\",
            @"\Microsoft\Windows\UpdateAssistant\",
            @"\Microsoft\Windows\WaaSMedic\",
            @"\Microsoft\Windows\WindowsUpdate\",
        };

        foreach (var folderPath in folderPaths)
        {
            try
            {
                var script = $"Get-ScheduledTask -TaskPath '{folderPath}' -ErrorAction SilentlyContinue | Disable-ScheduledTask -ErrorAction Stop";
                await powerShellRunner.RunScriptAsync(script).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to process tasks in {folderPath}: {ex.Message}");
                throw;
            }
        }
    }

    private async Task EnableUpdateTasksAsync()
    {
        var folderPaths = new[]
        {
            @"\Microsoft\Windows\UpdateOrchestrator\",
            @"\Microsoft\Windows\WindowsUpdate\",
        };

        foreach (var folderPath in folderPaths)
        {
            try
            {
                var script = $"Get-ScheduledTask -TaskPath '{folderPath}' -ErrorAction SilentlyContinue | Enable-ScheduledTask -ErrorAction Stop";
                await powerShellRunner.RunScriptAsync(script).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to process tasks in {folderPath}: {ex.Message}");
                throw;
            }
        }
    }

    private Task RestoreCriticalDllsAsync()
    {
        // A legacy backup needs controlled integrity/ACL repair, never automatic deletion.
        var systemDirectory = Environment.GetFolderPath(Environment.SpecialFolder.System);
        foreach (var dll in new[] { "WaaSMedicSvc", "wuaueng" })
        {
            var backupPath = System.IO.Path.Combine(systemDirectory, $"{dll}_BAK.dll");
            if (fileSystemService.FileExists(backupPath))
                throw new InvalidOperationException($"Legacy Windows Update backup detected: {backupPath}. Repair Windows component integrity before changing update policy. No files have been changed.");
        }
        return Task.CompletedTask;
    }

    private void ApplyRegistrySettingsForIndex(SettingDefinition setting, int index)
    {
        var options = setting.ComboBox?.Options;
        if (options == null || index < 0 || index >= options.Count)
            return;

        var valueMapping = options[index].ValueMappings;
        if (valueMapping == null)
            return;

        foreach (var registrySetting in setting.RegistrySettings)
        {
            try
            {
                if (valueMapping.TryGetValue(registrySetting.ValueName!, out var value))
                {
                    if (value == null)
                    {
                        if (!registryService.ApplySetting(registrySetting, false))
                            throw new InvalidOperationException($"Could not remove {registrySetting.ValueName}");
                    }
                    else
                    {
                        if (!registryService.ApplySetting(registrySetting, true, value))
                            throw new InvalidOperationException($"Could not write {registrySetting.ValueName}");
                    }
                }
            }
            catch (Exception ex)
            {
                logService.Log(LogLevel.Warning, $"Failed to apply registry setting {registrySetting.ValueName}: {ex.Message}");
                throw;
            }
        }
    }

    public async Task<int> GetCurrentUpdatePolicyIndexAsync()
    {
        if (AreCriticalDllsRenamed())
            return 3;

        if (IsUpdatesPaused())
            return 2;

        var deferFeature = registryService.GetValue(
            @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
            "DeferFeatureUpdates");

        if (deferFeature is int defer && defer == 1)
            return 1;

        return 0;
    }

    private bool AreCriticalDllsRenamed()
    {
        var dlls = new[] { "WaaSMedicSvc.dll", "wuaueng.dll" };

        foreach (var dll in dlls)
        {
            var dllPath = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), dll);
            var backupPath = System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), $"{System.IO.Path.GetFileNameWithoutExtension(dll)}_BAK.dll");

            if (fileSystemService.FileExists(backupPath) && !fileSystemService.FileExists(dllPath))
                return true;
        }

        return false;
    }

    private bool IsUpdatesPaused()
    {
        var pauseStart = registryService.GetValue(
            @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
            "PauseUpdatesStartTime");

        var pauseExpiry = registryService.GetValue(
            @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
            "PauseUpdatesExpiryTime");

        if (pauseStart != null || pauseExpiry != null)
            return true;

        var pausedQuality = registryService.GetValue(
            @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
            "PausedQualityDate");

        var pausedFeature = registryService.GetValue(
            @"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
            "PausedFeatureDate");

        if (pausedQuality != null || pausedFeature != null)
            return true;

        return false;
    }
}
