using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

/// <summary>Opt-in refresh rates scoped to an installed scheme and a specific monitor interface.</summary>
public sealed class DisplayRefreshService(IUserPreferencesService preferences, IDisplayRefreshOperations displays,
    IPowerValueOperations power, IPowerSettingsQueryService plans, ILogService log) : IDisplayRefreshService
{
    public const string ProfilesKey = "DisplayRefreshProfilesV1";
    private readonly SemaphoreSlim _gate = new(1, 1);
    public Task<IReadOnlyList<DisplayRefreshInfo>> GetDisplaysAsync() => Task.Run(displays.GetDisplays);
    private Task<Dictionary<string, List<DisplayRefreshPreference>>> ReadAsync() =>
        preferences.GetPreferenceAsync(ProfilesKey, new Dictionary<string, List<DisplayRefreshPreference>>());

    public async Task<IReadOnlyList<DisplayRefreshPreference>> GetProfileAsync(string schemeGuid,
        IReadOnlyList<DisplayRefreshInfo>? connected = null)
    {
        var profiles = await ReadAsync().ConfigureAwait(false);
        var stored = profiles.FirstOrDefault(p => Same(p.Key, schemeGuid)).Value;
        if (stored == null || stored.Count == 0) return Array.Empty<DisplayRefreshPreference>();
        var resolver = new DisplayProfileResolver(displays, connected ?? displays.GetCurrentDisplays());
        return resolver.Resolve(stored);
    }

    public async Task<DisplayRefreshResult> SaveAsync(string schemeGuid, string monitorId, int? hertz)
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        bool saved = false;
        try
        {
            if (!Guid.TryParse(schemeGuid, out var scheme) || string.IsNullOrWhiteSpace(monitorId))
                throw new InvalidOperationException("Select an installed power plan and a monitor.");
            plans.InvalidateCache();
            var installed = await plans.GetAvailablePowerPlansAsync().ConfigureAwait(false);
            if (!installed.Any(p => Guid.TryParse(p.Guid, out var id) && id == scheme))
                throw new InvalidOperationException("The power plan is no longer installed.");
            var connected = hertz.HasValue ? displays.GetDisplays() : displays.GetCurrentDisplays();
            if (hertz.HasValue)
            {
                var monitor = connected.SingleOrDefault(d => Same(d.MonitorId, monitorId));
                if (monitor == null || !monitor.SupportedHz.Contains(hertz.Value) || hertz.Value <= 1)
                    throw new InvalidOperationException("The refresh rate is unavailable at this monitor's current resolution. Refresh the list.");
            }
            var profiles = await ReadAsync().ConfigureAwait(false);
            // Fold safe aliases into the next explicit, atomic preferences save. Browsing,
            // logon and tray changes never rewrite display profiles.
            var resolver = new DisplayProfileResolver(displays, connected);
            var updated = profiles.ToDictionary(p => p.Key, p => resolver.Resolve(p.Value, preserveConflicts: true),
                StringComparer.OrdinalIgnoreCase);
            var entries = updated.GetValueOrDefault(scheme.ToString(), new())
                .Where(p => !Same(resolver.Target(p.MonitorId), monitorId) && !Same(p.MonitorId, monitorId)).ToList();
            if (hertz.HasValue) entries.Add(new(monitorId, hertz.Value));
            if (entries.Count == 0) updated.Remove(scheme.ToString());
            else updated[scheme.ToString()] = entries;
            var persistence = await preferences.SetPreferenceAsync(ProfilesKey, updated).ConfigureAwait(false);
            if (!persistence.Success) throw new InvalidOperationException(persistence.ErrorMessage ?? "Could not save the refresh rate.");
            saved = true;
            log.LogInformation($"[DisplayRefresh] Saved {scheme}: {monitorId} -> {hertz?.ToString() ?? "unchanged"}");
            // Saving an inactive plan must never switch the plan or change the current display.
            if (!hertz.HasValue) return new(true, true);
            if (power.GetActiveScheme(out var active) != 0)
                return new(false, true, Error: "The rate was saved, but the active power plan could not be read.");
            if (active != scheme) return new(true, true);
            return ApplyCore(updated, true);
        }
        catch (Exception ex) { log.LogError("[DisplayRefresh] Save failed", ex); return new(false, saved, Error: ex.Message); }
        finally { _gate.Release(); }
    }

    public async Task<DisplayRefreshResult> ApplyActiveAsync()
    {
        await _gate.WaitAsync().ConfigureAwait(false);
        try { return ApplyCore(await ReadAsync().ConfigureAwait(false), false); }
        catch (Exception ex) { log.LogError("[DisplayRefresh] Apply failed", ex); return new(false, false, Error: ex.Message); }
        finally { _gate.Release(); }
    }

    private DisplayRefreshResult ApplyCore(Dictionary<string, List<DisplayRefreshPreference>> profiles, bool saved)
    {
        // No opt-in means no display enumeration and no native writes on startup or plan changes.
        if (profiles.Count == 0) return new(true, saved);
        if (power.GetActiveScheme(out var active) != 0) return new(false, saved, Error: "Cannot read the active power plan.");
        var entries = profiles.FirstOrDefault(p => Guid.TryParse(p.Key, out var id) && id == active).Value;
        if (entries == null || entries.Count == 0) return new(true, saved);
        var connected = displays.GetCurrentDisplays();
        var resolved = new DisplayProfileResolver(displays, connected).Resolve(entries, applying: true);
        IReadOnlyList<DisplayRefreshInfo>? available = null;
        int applied = 0;
        bool pending = false;
        var errors = new List<string>();
        foreach (var entry in resolved)
        {
            if (power.GetActiveScheme(out var current) != 0 || current != active)
                return new(false, saved, applied, "The active power plan changed; refresh application stopped.");
            var monitor = connected.SingleOrDefault(d => Same(d.MonitorId, entry.MonitorId));
            if (monitor == null) { pending = true; log.LogInformation($"[DisplayRefresh] Monitor disconnected: {entry.MonitorId}"); continue; }
            if (entry.Hertz <= 1)
            { errors.Add($"{monitor.Name}: invalid saved refresh rate."); continue; }
            if (monitor.CurrentHz == entry.Hertz)
            {
                applied++;
                if (saved) log.LogInformation($"[DisplayRefresh] Windows verified {monitor.Name}: {entry.Hertz} Hz ({active})");
                continue;
            }
            // Polling reads only the current mode. Enumerate capabilities only when a correction is needed.
            available ??= displays.GetDisplays();
            var supported = available.SingleOrDefault(d => Same(d.MonitorId, entry.MonitorId));
            if (supported == null || !supported.SupportedHz.Contains(entry.Hertz))
            { errors.Add($"{monitor.Name}: {entry.Hertz} Hz is unavailable at {monitor.Width}×{monitor.Height}."); continue; }
            if (power.GetActiveScheme(out current) != 0 || current != active)
                return new(false, saved, applied, "The active power plan changed before applying the refresh rate.");
            log.LogInformation($"[DisplayRefresh] Correcting {monitor.Name}: current {monitor.CurrentHz} Hz, saved {entry.Hertz} Hz ({active})");
            var result = displays.SetRefreshRate(entry.MonitorId, entry.Hertz);
            if (result.Success) { applied++; log.LogInformation($"[DisplayRefresh] Windows verified {monitor.Name}: {entry.Hertz} Hz ({active})"); }
            else errors.Add(result.ErrorMessage ?? "Windows rejected the refresh rate.");
        }
        if (errors.Count > 0) log.LogWarning("[DisplayRefresh] " + string.Join("; ", errors));
        return new(errors.Count == 0, saved, applied, errors.Count == 0 ? null : string.Join("; ", errors), pending);
    }
    private static bool Same(string a, string b) => string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
}
