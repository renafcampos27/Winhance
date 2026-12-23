using Winhance.Core.Features.Common.Models;

namespace Winhance.Core.Features.Common.Events;

public sealed record DisplayRefreshProfileSavedEvent(string PlanGuid, DisplayRefreshResult Result) : IDomainEvent
{
    public DateTime Timestamp { get; } = DateTime.UtcNow;
    public Guid EventId { get; } = Guid.NewGuid();
}
