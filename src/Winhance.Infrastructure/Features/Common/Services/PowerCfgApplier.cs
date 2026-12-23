using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Common.Native;
using Winhance.Infrastructure.Features.Common.Utilities;

namespace Winhance.Infrastructure.Features.Common.Services;

public class PowerCfgApplier(
    IPowerSettingsQueryService powerSettingsQueryService,
    IHardwareDetectionService hardwareDetectionService,
    IComboBoxResolver comboBoxResolver,
    ILogService logService,
    IPowerValueOperations? powerValueOperations = null) : IPowerCfgApplier
{
    private readonly IPowerValueOperations _native = powerValueOperations ?? new PowerValueOperations();
    internal static readonly System.Threading.SemaphoreSlim WriterLock = new(1, 1);

    public async Task<OperationResult> ApplyPowerCfgSettingsAsync(SettingDefinition setting, bool enable, object? value)
    {
        await WriterLock.WaitAsync().ConfigureAwait(false);
        try { return await ApplyCoreAsync(setting, enable, value).ConfigureAwait(false); }
        catch (Exception ex)
        {
            logService.Log(LogLevel.Error, $"[PowerCfgApplier] Failed to apply '{setting.Id}': {ex.Message}");
            return OperationResult.Failed(ex.Message, ex);
        }
        finally { powerSettingsQueryService.InvalidateCache(); WriterLock.Release(); }
    }

    private async Task<OperationResult> ApplyCoreAsync(SettingDefinition setting, bool enable, object? value)
    {
        if (setting.PowerCfgSettings == null || setting.PowerCfgSettings.Count == 0)
            return OperationResult.Succeeded();

        if (value is Dictionary<string, object?> supplied &&
            (!supplied.TryGetValue("ACValue", out var suppliedAc) || suppliedAc == null ||
             !supplied.TryGetValue("DCValue", out var suppliedDc) || suppliedDc == null))
            return OperationResult.Failed("Both ACValue and DCValue must be supplied; no values were changed.");

        if (setting.InputType == InputType.Selection && value is int custom && custom == ComboBoxConstants.CustomStateIndex)
            return OperationResult.Succeeded(); // "Custom" is an observed value, never a request to write zero.

        if (setting.InputType == InputType.Selection &&
            setting.PowerCfgSettings[0].PowerModeSupport == PowerModeSupport.Separate &&
            value is ValueTuple<int, int> tupleSeparate)
        {
            logService.Log(LogLevel.Info, $"[PowerCfgApplier] Applying PowerCfg settings for '{setting.Id}' with separate AC/DC Selection tuple");

            var acPowerCfgValue = comboBoxResolver.GetValueFromIndex(setting, tupleSeparate.Item1);
            var dcPowerCfgValue = comboBoxResolver.GetValueFromIndex(setting, tupleSeparate.Item2);

            var convertedDict = new Dictionary<string, object?>
            {
                ["ACValue"] = acPowerCfgValue,
                ["DCValue"] = dcPowerCfgValue,
                ["PreserveAC"] = tupleSeparate.Item1 == ComboBoxConstants.CustomStateIndex,
                ["PreserveDC"] = tupleSeparate.Item2 == ComboBoxConstants.CustomStateIndex
            };

            await ExecutePowerCfgSettings(setting.PowerCfgSettings, convertedDict, await hardwareDetectionService.HasBatteryAsync().ConfigureAwait(false)).ConfigureAwait(false);
        }
        else if (setting.InputType == InputType.Selection &&
            setting.PowerCfgSettings[0].PowerModeSupport == PowerModeSupport.Separate &&
            value is Dictionary<string, object?> dict)
        {
            logService.Log(LogLevel.Info, $"[PowerCfgApplier] Applying PowerCfg settings for '{setting.Id}' with separate AC/DC Selection values");

            var acIndex = ExtractIndexFromValue(dict.TryGetValue("ACValue", out var acVal) ? acVal : 0);
            var dcIndex = ExtractIndexFromValue(dict.TryGetValue("DCValue", out var dcVal) ? dcVal : 0);

            var acPowerCfgValue = comboBoxResolver.GetValueFromIndex(setting, acIndex);
            var dcPowerCfgValue = comboBoxResolver.GetValueFromIndex(setting, dcIndex);

            var convertedDict = new Dictionary<string, object?>
            {
                ["ACValue"] = acPowerCfgValue,
                ["DCValue"] = dcPowerCfgValue,
                ["PreserveAC"] = acIndex == ComboBoxConstants.CustomStateIndex,
                ["PreserveDC"] = dcIndex == ComboBoxConstants.CustomStateIndex
            };

            await ExecutePowerCfgSettings(setting.PowerCfgSettings, convertedDict, await hardwareDetectionService.HasBatteryAsync().ConfigureAwait(false)).ConfigureAwait(false);
        }
        else if (setting.InputType == InputType.NumericRange &&
                 setting.PowerCfgSettings[0].PowerModeSupport == PowerModeSupport.Separate &&
                 value is Dictionary<string, object?> numericDict)
        {
            logService.Log(LogLevel.Info, $"[PowerCfgApplier] Applying PowerCfg settings for '{setting.Id}' with separate AC/DC NumericRange values");

            var acValue = numericDict.TryGetValue("ACValue", out var ac) ? ExtractSingleValue(ac) : 0;
            var dcValue = numericDict.TryGetValue("DCValue", out var dc) ? ExtractSingleValue(dc) : 0;

            var displayUnits = GetDisplayUnits(setting);
            var acSystemValue = ConvertToSystemUnits(acValue, displayUnits);
            var dcSystemValue = ConvertToSystemUnits(dcValue, displayUnits);

            var convertedDict = new Dictionary<string, object?>
            {
                ["ACValue"] = acSystemValue,
                ["DCValue"] = dcSystemValue
            };

            await ExecutePowerCfgSettings(setting.PowerCfgSettings, convertedDict, await hardwareDetectionService.HasBatteryAsync().ConfigureAwait(false)).ConfigureAwait(false);
        }
        else
        {
            if (setting.InputType == InputType.NumericRange && value == null)
            {
                logService.Log(LogLevel.Debug, $"[PowerCfgApplier] Skipping PowerCfg setting '{setting.Id}' - no value provided (old config format)");
                return OperationResult.Succeeded();
            }

            int valueToApply = setting.InputType switch
            {
                InputType.Toggle => enable ? 1 : 0,
                InputType.Selection when value is int index => comboBoxResolver.GetValueFromIndex(setting, index),
                InputType.NumericRange when value != null => ConvertToSystemUnits(NumericConversionHelper.ConvertNumericValue(value), GetDisplayUnits(setting)),
                _ => throw new NotSupportedException($"Input type '{setting.InputType}' not supported for PowerCfg operations")
            };

            logService.Log(LogLevel.Info, $"[PowerCfgApplier] Applying {setting.PowerCfgSettings.Count} PowerCfg settings for '{setting.Id}' with value: {valueToApply}");
            await ExecutePowerCfgSettings(setting.PowerCfgSettings, valueToApply, await hardwareDetectionService.HasBatteryAsync().ConfigureAwait(false)).ConfigureAwait(false);
        }

        return OperationResult.Succeeded();
    }

    private Task ExecutePowerCfgSettings(IReadOnlyList<PowerCfgSetting> settings, object value, bool hasBattery = true)
    {
        Check(_native.GetActiveScheme(out var scheme), "read active scheme");
        // Read and validate the complete request before the first write.
        var changes = new List<(Guid Subgroup, Guid Setting, bool Ac, uint Previous, uint Requested)>();
        foreach (var setting in settings)
        {
            var subgroup = Guid.Parse(setting.SubgroupGuid);
            var settingGuid = Guid.Parse(setting.SettingGuid);
            var (ac, dc) = ExtractACDCValues(value);
            if (ac < 0 || dc < 0) throw new ArgumentOutOfRangeException(nameof(value));
            foreach (var isAc in new[] { true, false })
            {
                if (value is Dictionary<string, object?> preserve &&
                    preserve.TryGetValue(isAc ? "PreserveAC" : "PreserveDC", out var keep) && keep is true) continue;
                if ((!isAc && !hasBattery) ||
                    (isAc && setting.PowerModeSupport == PowerModeSupport.DCOnly) ||
                    (!isAc && setting.PowerModeSupport == PowerModeSupport.ACOnly)) continue;
                Check(_native.Read(scheme, subgroup, settingGuid, isAc, out var previous), "read power value");
                var requested = checked((uint)(isAc ? ac : dc));
                if (previous != requested) changes.Add((subgroup, settingGuid, isAc, previous, requested));
            }
        }
        var written = new List<(Guid Subgroup, Guid Setting, bool Ac, uint Previous, uint Requested)>();
        try
        {
            foreach (var change in changes)
            {
                Check(_native.GetActiveScheme(out var current), "recheck active scheme");
                if (current != scheme) throw new InvalidOperationException("The active power scheme changed during this operation.");
                // Windows may mutate the value before returning an error, and expose it only after activation.
                written.Add(change);
                Check(_native.Write(scheme, change.Subgroup, change.Setting, change.Ac, change.Requested), "write power value");
            }
            if (written.Count > 0)
            {
                Check(_native.GetActiveScheme(out var current), "check scheme before activation");
                if (current != scheme) throw new InvalidOperationException("The active power scheme changed before activation.");
                Check(_native.Activate(scheme), "activate power scheme");
                foreach (var change in written)
                {
                    Check(_native.Read(scheme, change.Subgroup, change.Setting, change.Ac, out var actual), "verify activated power value");
                    if (actual != change.Requested) throw new InvalidOperationException("The activated power value did not match the request.");
                }
                Check(_native.GetActiveScheme(out var verified), "verify active scheme");
                if (verified != scheme) throw new InvalidOperationException("The active power scheme changed during verification.");
            }
        }
        catch (Exception failure)
        {
            bool restored = true;
            foreach (var change in written.AsEnumerable().Reverse())
            {
                var rollback = _native.Write(scheme, change.Subgroup, change.Setting, change.Ac, change.Previous);
                restored &= rollback == 0;
                if (rollback != 0) logService.Log(LogLevel.Error, $"Power rollback failed: {change.Setting}, code {rollback}");
            }
            if (written.Count > 0)
            {
                if (_native.GetActiveScheme(out var current) != 0) restored = false;
                else if (current == scheme) restored &= _native.Activate(scheme) == 0;
                foreach (var change in written)
                    restored &= _native.Read(scheme, change.Subgroup, change.Setting, change.Ac, out var actual) == 0
                        && actual == change.Previous;
            }
            if (!restored)
                throw new InvalidOperationException($"{failure.Message} Power rollback could not be confirmed.", failure);
            throw;
        }
        logService.Log(LogLevel.Info, $"[PowerCfgApplier] Verified {written.Count} power changes for {scheme}");
        return Task.CompletedTask;
    }

    private static void Check(uint result, string operation)
    {
        if (result != 0) throw new InvalidOperationException($"Could not {operation} (Windows error {result}).");
    }

    private int ConvertToSystemUnits(int displayValue, string? units)
    {
        return units?.ToLowerInvariant() switch
        {
            "minutes" => checked(displayValue * 60),
            "hours" => checked(displayValue * 3600),
            // Mirror of UnitConversionHelper: "Milliseconds" is the only setting where the
            // system unit and display unit match 1:1. Was `/ 1000`, which silently divided
            // every USB suspend timeout write by 1000.
            "milliseconds" => displayValue,
            _ => displayValue
        };
    }

    private string GetDisplayUnits(SettingDefinition setting)
    {
        if (setting.NumericRange?.Units is { } unitsStr)
            return unitsStr;
        return setting.PowerCfgSettings?[0]?.Units ?? string.Empty;
    }

    private int ExtractSingleValue(object? value)
    {
        return value switch
        {
            int intVal => intVal,
            long longVal => checked((int)longVal),
            double doubleVal when double.IsFinite(doubleVal) && doubleVal == Math.Truncate(doubleVal) => checked((int)doubleVal),
            float floatVal when float.IsFinite(floatVal) && floatVal == MathF.Truncate(floatVal) => checked((int)floatVal),
            string stringVal when int.TryParse(stringVal, NumberStyles.Integer, CultureInfo.InvariantCulture, out int parsed) => parsed,
            ValueTuple<int, int> tuple => tuple.Item1,
            System.Text.Json.JsonElement je when je.TryGetInt32(out int jsonInt) => jsonInt,
            _ => throw new ArgumentException($"Cannot convert '{value}' (type: {value?.GetType().Name ?? "null"}) to single numeric value")
        };
    }

    private (int acValue, int dcValue) ExtractACDCValues(object value)
    {
        if (value is ValueTuple<object, object> tuple)
        {
            return (ExtractSingleValue(tuple.Item1), ExtractSingleValue(tuple.Item2));
        }

        if (value is Dictionary<string, object?> dict)
        {
            var acValue = dict.TryGetValue("ACValue", out var ac) ? ExtractSingleValue(ac) : throw new ArgumentException("Missing ACValue");
            var dcValue = dict.TryGetValue("DCValue", out var dc) ? ExtractSingleValue(dc) : throw new ArgumentException("Missing DCValue");
            return (acValue, dcValue);
        }

        var singleValue = ExtractSingleValue(value);
        return (singleValue, singleValue);
    }

    private int ExtractIndexFromValue(object? value)
    {
        if (value == null) throw new ArgumentException("Missing selection index");

        if (value.GetType().Name == "ComboBoxOption")
        {
            var valueProp = value.GetType().GetProperty("Value");
            if (valueProp != null)
            {
                var innerValue = valueProp.GetValue(value);
                if (innerValue is int intVal)
                    return intVal;
            }
        }

        if (value is int directInt)
            return directInt;

        if (value is System.Text.Json.JsonElement je)
            return je.TryGetInt32(out int jsonInt) ? jsonInt : throw new ArgumentException("Invalid selection index");

        if (int.TryParse(value.ToString(), NumberStyles.Integer, CultureInfo.InvariantCulture, out int parsed))
            return parsed;

        throw new ArgumentException("Invalid selection index");
    }
}
