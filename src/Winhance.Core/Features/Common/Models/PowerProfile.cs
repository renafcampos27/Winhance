namespace Winhance.Core.Features.Common.Models;

// Inputs use display values/selection indices; stored entries use native Windows values.
public sealed record PowerProfileEdit(string SettingId, string Name, int? AcValue, int? DcValue);
public sealed record PowerProfileEntry(string SettingId, string Name, Guid Subgroup, Guid Setting, bool Ac, uint Value);
public sealed record PowerProfileSnapshot(int Version, string PlanGuid, DateTimeOffset SavedAt, List<PowerProfileEntry> Values);
public sealed record PowerProfileResult(bool Success, bool Saved, int VerifiedCount, string? Error = null);
