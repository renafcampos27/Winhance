using Winhance.Core.Features.Common.Models;

namespace Winhance.Core.Features.Common.Interfaces;

public interface IDisplayRefreshService
{
    Task<IReadOnlyList<DisplayRefreshInfo>> GetDisplaysAsync();
    Task<IReadOnlyList<DisplayRefreshPreference>> GetProfileAsync(string schemeGuid,
        IReadOnlyList<DisplayRefreshInfo>? connected = null);
    Task<DisplayRefreshResult> SaveAsync(string schemeGuid, string monitorId, int? hertz);
    Task<DisplayRefreshResult> ApplyActiveAsync();
}

public interface IDisplayRefreshOperations
{
    IReadOnlyList<DisplayRefreshInfo> GetDisplays();
    IReadOnlyList<DisplayRefreshInfo> GetCurrentDisplays() => GetDisplays();
    string? ResolveInternalPanel(string savedId) => null;
    OperationResult SetRefreshRate(string monitorId, int hertz);
}
