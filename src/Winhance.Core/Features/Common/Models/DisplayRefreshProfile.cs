namespace Winhance.Core.Features.Common.Models;

public sealed record DisplayRefreshInfo(string MonitorId, string Name, int Width, int Height,
    int CurrentHz, IReadOnlyList<int> SupportedHz);
public sealed record DisplayRefreshPreference(string MonitorId, int Hertz);
public sealed record DisplayRefreshResult(bool Success, bool Saved, int AppliedCount = 0, string? Error = null, bool Pending = false);
