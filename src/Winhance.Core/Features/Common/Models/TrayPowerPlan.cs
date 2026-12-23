namespace Winhance.Core.Features.Common.Models;

public sealed record TrayPowerPlan(int Slot, string Guid, string Name, bool IsAvailable, bool IsActive);
