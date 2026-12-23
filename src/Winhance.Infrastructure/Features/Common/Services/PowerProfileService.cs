using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

/// <summary>Explicit per-scheme desired values, persisted before applying and verified after activation.</summary>
public sealed class PowerProfileService(
    IUserPreferencesService preferences, IPowerValueOperations native,
    IPowerSettingsQueryService query, IHardwareDetectionService hardware,
    ILogService log, ITaskProgressService? progress = null) : IPowerProfileService
{
    public const string ProfilesKey = "SavedPowerValueProfilesV1";
    public const string AutoApplyKey = "ReapplySavedPowerValues";
    private static readonly IReadOnlyDictionary<string, SettingDefinition> Definitions =
        PowerOptimizations.GetPowerOptimizations().Settings.Where(s => s.PowerCfgSettings?.Count > 0).ToDictionary(s => s.Id);

    public async Task<PowerProfileResult> SaveAndApplyAsync(string expectedPlanGuid, IReadOnlyList<PowerProfileEdit> values)
    {
        await PowerCfgApplier.WriterLock.WaitAsync().ConfigureAwait(false);
        bool saved = false;
        try
        {
            Report("A validar o plano de energia...", 5);
            var scheme = await ValidateTargetAsync(expectedPlanGuid).ConfigureAwait(false);
            var hasBattery = await hardware.HasBatteryAsync().ConfigureAwait(false);
            var entries = new List<PowerProfileEntry>();
            if (values.Count == 0) throw new InvalidOperationException("No editable power values were supplied.");
            foreach (var edit in values)
            {
                if (!Definitions.TryGetValue(edit.SettingId, out var definition))
                    throw new InvalidOperationException($"Unknown power setting: {edit.Name}");
                foreach (var power in definition.PowerCfgSettings!)
                foreach (var ac in new[] { true, false })
                {
                    if ((!ac && !hasBattery) || (ac && power.PowerModeSupport == PowerModeSupport.DCOnly) ||
                        (!ac && power.PowerModeSupport == PowerModeSupport.ACOnly)) continue;
                    var input = (ac ? edit.AcValue : edit.DcValue) ?? throw new InvalidOperationException($"{edit.Name}: missing {(ac ? "AC" : "DC")} value.");
                    var subgroup = Guid.Parse(power.SubgroupGuid); var setting = Guid.Parse(power.SettingGuid);
                    uint value;
                    if (definition.InputType == InputType.Selection)
                    {
                        if (input == ComboBoxConstants.CustomStateIndex)
                            Check(native.Read(scheme, subgroup, setting, ac, out value), edit.Name, "read custom value");
                        else
                        {
                            if (input < 0 || definition.ComboBox?.Options == null || input >= definition.ComboBox.Options.Count)
                                throw new InvalidOperationException($"{edit.Name}: invalid mode selection.");
                            var option = definition.ComboBox.Options[input];
                            var mapped = option.ValueMappings?.GetValueOrDefault("PowerCfgValue");
                            value = checked((uint)(mapped != null ? Convert.ToInt32(mapped, System.Globalization.CultureInfo.InvariantCulture) : option.SimpleValue ?? input));
                        }
                    }
                    else if (definition.InputType == InputType.NumericRange)
                    {
                        var range = definition.NumericRange ?? throw new InvalidOperationException($"{edit.Name}: missing range.");
                        if (input < range.MinValue || input > range.MaxValue) throw new InvalidOperationException($"{edit.Name}: value outside the supported range.");
                        var converted = ToNative(input, range.Units ?? power.Units);
                        if (converted < 0 || converted > uint.MaxValue)
                            throw new InvalidOperationException($"{edit.Name}: value exceeds the range supported by Windows ({(ac ? "AC" : "DC")}).");
                        value = (uint)converted;
                    }
                    else if (definition.InputType == InputType.Toggle && input is 0 or 1) value = (uint)input;
                    else throw new InvalidOperationException($"{edit.Name}: unsupported input.");
                    entries.Add(new(edit.SettingId, edit.Name, subgroup, setting, ac, value));
                }
            }
            var snapshot = new PowerProfileSnapshot(1, scheme.ToString(), DateTimeOffset.UtcNow, entries);
            ValidateSnapshot(snapshot, scheme);
            if (entries.Count == 0) throw new InvalidOperationException("No applicable power values were supplied.");
            var profiles = await preferences.GetPreferenceAsync(ProfilesKey, new Dictionary<string, PowerProfileSnapshot>()).ConfigureAwait(false);
            var updated = new Dictionary<string, PowerProfileSnapshot>(profiles, StringComparer.OrdinalIgnoreCase) { [scheme.ToString()] = snapshot };
            Report($"A guardar {entries.Count} valores AC/DC...", 15);
            var persistence = await preferences.SetPreferenceAsync(ProfilesKey, updated).ConfigureAwait(false);
            if (!persistence.Success) throw new InvalidOperationException(persistence.ErrorMessage ?? "Could not save power values.");
            saved = true;
            return ApplyCore(snapshot, scheme, saved);
        }
        catch (Exception ex) { Report("Erro: " + ex.Message, 100); return new(false, saved, 0, ex.Message); }
        finally { query.InvalidateCache(); PowerCfgApplier.WriterLock.Release(); }
    }

    public async Task<PowerProfileResult> ApplySavedAsync(string expectedPlanGuid)
    {
        await PowerCfgApplier.WriterLock.WaitAsync().ConfigureAwait(false);
        bool saved = false;
        try
        {
            if (!await preferences.GetPreferenceAsync(AutoApplyKey, true).ConfigureAwait(false)) return new(true, false, 0);
            var profiles = await preferences.GetPreferenceAsync(ProfilesKey, new Dictionary<string, PowerProfileSnapshot>()).ConfigureAwait(false);
            var pair = profiles.FirstOrDefault(p => string.Equals(p.Key, expectedPlanGuid, StringComparison.OrdinalIgnoreCase));
            if (pair.Value == null) return new(true, false, 0);
            saved = true;
            var scheme = await ValidateTargetAsync(expectedPlanGuid).ConfigureAwait(false);
            ValidateSnapshot(pair.Value, scheme);
            var hasBattery = await hardware.HasBatteryAsync().ConfigureAwait(false);
            var applicable = pair.Value with { Values = pair.Value.Values.Where(v => v.Ac || hasBattery).ToList() };
            return ApplyCore(applicable, scheme, saved);
        }
        catch (Exception ex) { Report("Erro: " + ex.Message, 100); return new(false, saved, 0, ex.Message); }
        finally { query.InvalidateCache(); PowerCfgApplier.WriterLock.Release(); }
    }

    private async Task<Guid> ValidateTargetAsync(string planGuid)
    {
        if (!Guid.TryParse(planGuid, out var scheme)) throw new InvalidOperationException("Invalid power plan.");
        RequireActive(scheme);
        query.InvalidateCache();
        var installed = await query.GetAvailablePowerPlansAsync().ConfigureAwait(false);
        if (!installed.Any(p => Guid.TryParse(p.Guid, out var guid) && guid == scheme))
            throw new InvalidOperationException("The power plan is no longer installed.");
        return scheme;
    }

    // Metadata bounds may exceed a native DWORD after conversion (e.g. int.MaxValue minutes).
    // Validate bounds in 64 bits; restrict only actual requested values to Windows' DWORD range.
    private static long ToNative(int value, string? units) => units?.ToLowerInvariant() switch
    { "minutes" => (long)value * 60, "hours" => (long)value * 3600, _ => value };

    private static void ValidateSnapshot(PowerProfileSnapshot snapshot, Guid scheme)
    {
        if (snapshot.Version != 1 || !Guid.TryParse(snapshot.PlanGuid, out var stored) || stored != scheme || snapshot.Values == null || snapshot.Values.Count == 0)
            throw new InvalidOperationException("Invalid saved power profile.");
        var keys = new HashSet<(Guid, Guid, bool)>();
        foreach (var entry in snapshot.Values)
        {
            if (!Definitions.TryGetValue(entry.SettingId, out var definition) ||
                !definition.PowerCfgSettings!.Any(p => Guid.Parse(p.SubgroupGuid) == entry.Subgroup && Guid.Parse(p.SettingGuid) == entry.Setting &&
                    !(entry.Ac && p.PowerModeSupport == PowerModeSupport.DCOnly) && !(!entry.Ac && p.PowerModeSupport == PowerModeSupport.ACOnly)) ||
                !keys.Add((entry.Subgroup, entry.Setting, entry.Ac)))
                throw new InvalidOperationException("Saved profile contains unsupported or duplicate power settings.");
            if (definition.NumericRange is { } range &&
                (entry.Value < ToNative(range.MinValue, range.Units) || entry.Value > ToNative(range.MaxValue, range.Units)))
                throw new InvalidOperationException($"{entry.Name}: saved value outside the supported range.");
        }
    }

    private PowerProfileResult ApplyCore(PowerProfileSnapshot snapshot, Guid scheme, bool saved)
    {
        // Preflight all reads before mutating anything; always address the captured scheme explicitly.
        var previous = new List<(PowerProfileEntry Entry, uint Value)>();
        foreach (var entry in snapshot.Values)
        {
            RequireActive(scheme);
            Check(native.Read(scheme, entry.Subgroup, entry.Setting, entry.Ac, out var old), entry.Name, "read previous value");
            previous.Add((entry, old));
        }
        Report($"Leitura inicial concluída: {previous.Count} valores.", 30);
        var written = new List<(PowerProfileEntry Entry, uint Value)>();
        try
        {
            foreach (var item in previous.Where(p => p.Entry.Value != p.Value))
            {
                RequireActive(scheme);
                // Include attempts: a failing provider may have written before returning its error.
                Report($"Aplicar: {item.Entry.Name} ({(item.Entry.Ac ? "AC" : "DC")}) = {item.Entry.Value}", 30 + 45.0 * written.Count / Math.Max(1, previous.Count));
                written.Add(item);
                Check(native.Write(scheme, item.Entry.Subgroup, item.Entry.Setting, item.Entry.Ac, item.Entry.Value), item.Entry.Name, "write value");
            }
            if (written.Count > 0)
            {
                RequireActive(scheme);
                Report("A ativar e confirmar os valores no Windows...", 80);
                Check(native.Activate(scheme), "Power plan", "activate saved values");
                RequireActive(scheme);

                var retry = new List<(PowerProfileEntry Entry, uint Value)>();
                foreach (var item in previous)
                {
                    var entry = item.Entry;
                    Check(native.Read(scheme, entry.Subgroup, entry.Setting, entry.Ac, out var actual), entry.Name, "verify activated value");
                    if (actual == entry.Value) continue;
                    if (entry.Value == 0 && IsCpuMinimum(entry))
                        retry.Add(item);
                    else
                        throw Mismatch(entry, actual);
                }

                if (retry.Count > 0)
                {
                    // A CPU minimum accepted by the plan can still read as its old
                    // value on first activation. Retry AC/DC together, once.
                    foreach (var item in retry)
                    {
                        RequireActive(scheme);
                        var entry = item.Entry;
                        if (!written.Contains(item)) written.Add(item);
                        Check(native.Write(scheme, entry.Subgroup, entry.Setting, entry.Ac, entry.Value), entry.Name, "retry minimum value");
                    }
                    RequireActive(scheme);
                    Check(native.Activate(scheme), "Power plan", "activate retried values");
                    RequireActive(scheme);
                    foreach (var entry in snapshot.Values)
                    {
                        Check(native.Read(scheme, entry.Subgroup, entry.Setting, entry.Ac, out var actual), entry.Name, "verify retried value");
                        if (actual != entry.Value) throw Mismatch(entry, actual);
                    }
                }
            }
            RequireActive(scheme);
            log.Log(LogLevel.Info, $"[PowerProfile] Verified {snapshot.Values.Count} saved values for {scheme}.");
            Report($"Concluído: {snapshot.Values.Count} valores guardados e confirmados pelo Windows.", 100);
            return new(true, saved, snapshot.Values.Count);
        }
        catch (Exception ex)
        {
            var rollbackFailures = new List<string>();
            foreach (var item in written.AsEnumerable().Reverse())
            {
                var e = item.Entry;
                if (native.Write(scheme, e.Subgroup, e.Setting, e.Ac, item.Value) != 0)
                    rollbackFailures.Add(e.Name);
            }
            if (native.GetActiveScheme(out var current) == 0 && current == scheme && written.Count > 0 && native.Activate(scheme) != 0)
                rollbackFailures.Add("Power plan activation");
            foreach (var item in written)
                if (native.Read(scheme, item.Entry.Subgroup, item.Entry.Setting, item.Entry.Ac, out var restored) != 0 || restored != item.Value)
                    rollbackFailures.Add(item.Entry.Name);
            var error = ex.Message + (rollbackFailures.Count > 0 ? " Rollback could not be confirmed: " + string.Join(", ", rollbackFailures.Distinct()) : "");
            log.Log(LogLevel.Error, $"[PowerProfile] {error}");
            Report("Erro: " + error, 100);
            return new(false, saved, 0, error);
        }
    }

    private static bool IsCpuMinimum(PowerProfileEntry entry) =>
        entry.SettingId is "processor-min-state" or "processor-core-parking-min-cores";

    private static InvalidOperationException Mismatch(PowerProfileEntry entry, uint actual)
    {
        if (IsCpuMinimum(entry))
            return new($"{entry.Name} ({(entry.Ac ? "AC" : "DC")}): pedido {entry.Value}%, o Windows devolveu {actual}%.");
        return new($"{entry.Name}: Windows changed or rejected the requested value ({entry.Value} requested, {actual} read).");
    }

    private void Report(string message, double percentage)
    {
        if (progress?.IsTaskRunning == true)
            progress.UpdateDetailedProgress(new TaskProgressDetail { Progress = percentage, StatusText = message,
                TerminalOutput = message, IsIndeterminate = false });
    }

    private void RequireActive(Guid expected)
    {
        Check(native.GetActiveScheme(out var current), "Power plan", "read active plan");
        if (current != expected) throw new InvalidOperationException("The active plan changed. Reload its values before saving.");
    }
    private static void Check(uint code, string name, string operation)
    { if (code != 0) throw new InvalidOperationException($"{name}: could not {operation} (Windows {code})."); }
}
