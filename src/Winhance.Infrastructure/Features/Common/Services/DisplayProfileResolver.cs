using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

internal sealed class DisplayProfileResolver(IDisplayRefreshOperations displays, IReadOnlyList<DisplayRefreshInfo> connected)
{
    private static readonly StringComparer Ids = StringComparer.OrdinalIgnoreCase;
    private readonly Dictionary<string, string> _targets = new(Ids);

    public string Target(string savedId)
    {
        if (_targets.TryGetValue(savedId, out var cached)) return cached;
        if (connected.Any(d => Ids.Equals(d.MonitorId, savedId))) return _targets[savedId] = savedId;
        var replacement = displays.ResolveInternalPanel(savedId);
        var panel = replacement == null ? null : connected.SingleOrDefault(d => Ids.Equals(d.MonitorId, replacement));
        return _targets[savedId] = panel?.MonitorId ?? savedId;
    }

    public List<DisplayRefreshPreference> Resolve(IReadOnlyList<DisplayRefreshPreference> entries,
        bool preserveConflicts = false, bool applying = false)
    {
        var result = new List<DisplayRefreshPreference>();
        foreach (var group in entries.GroupBy(p => Target(p.MonitorId), Ids))
        {
            if (group.All(p => p.Hertz == group.First().Hertz))
            {
                result.Add(new(group.Key, group.First().Hertz));
                continue;
            }

            // Keep conflicting entries on disk until the user chooses a rate.
            // A unique exact choice takes precedence over obsolete paths at runtime.
            var exact = group.Where(p => Ids.Equals(p.MonitorId, group.Key)).ToArray();
            if (!preserveConflicts && exact.Length > 0 && exact.All(p => p.Hertz == exact[0].Hertz))
                result.Add(exact[0]);
            else if (applying)
                throw new InvalidOperationException("Conflicting saved refresh rates. Select a rate in Energy.");
            else
                result.AddRange(group);
        }
        return result;
    }
}
