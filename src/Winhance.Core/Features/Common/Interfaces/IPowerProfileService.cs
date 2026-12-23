using Winhance.Core.Features.Common.Models;
namespace Winhance.Core.Features.Common.Interfaces;
public interface IPowerProfileService
{
    Task<PowerProfileResult> SaveAndApplyAsync(string expectedPlanGuid, IReadOnlyList<PowerProfileEdit> values);
    Task<PowerProfileResult> ApplySavedAsync(string expectedPlanGuid);
}
