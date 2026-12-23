using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.Core.Features.Common.Interfaces;

public interface ITrayPowerPlanService
{
    Task<IReadOnlyList<PowerPlan>> GetAvailablePlansAsync();
    Task<IReadOnlyList<TrayPowerPlan>> GetMenuAsync();
    Task<OperationResult> SaveShortcutsAsync(IReadOnlyList<string> schemeGuids);
    Task<OperationResult> ActivateAsync(string schemeGuid);
    Task<OperationResult> RememberSelectionAsync(string schemeGuid);
    Task<OperationResult> RestoreLastSelectionAsync();
}
