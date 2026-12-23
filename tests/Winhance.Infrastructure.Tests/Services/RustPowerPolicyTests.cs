using System.Text.Json;
using FluentAssertions;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class RustPowerPolicyTests
{
    [Fact]
    public void RustPowerPolicyMatchesTheDesktopAllowlistAndNumericBounds()
    {
        using var resource = typeof(RustPowerPolicyTests).Assembly.GetManifestResourceStream("RustPowerPolicy.json")!;
        using var policy = JsonDocument.Parse(resource);
        var rust = policy.RootElement.EnumerateArray().Select(rule => new Rule(
            rule.GetProperty("id").GetString()!,
            rule.GetProperty("subgroup").GetGuid(),
            rule.GetProperty("setting").GetGuid(),
            rule.GetProperty("ac").GetBoolean(),
            rule.GetProperty("dc").GetBoolean(),
            rule.GetProperty("min").GetInt64(),
            rule.GetProperty("max").GetInt64()));
        var desktop = PowerOptimizations.GetPowerOptimizations().Settings
            .SelectMany(setting => (setting.PowerCfgSettings ?? []).Select(power => new Rule(
                setting.Id, Guid.Parse(power.SubgroupGuid), Guid.Parse(power.SettingGuid),
                power.PowerModeSupport != PowerModeSupport.DCOnly,
                power.PowerModeSupport != PowerModeSupport.ACOnly,
                setting.NumericRange is { } range ? NativeBound(range.MinValue, range.Units) : 0,
                setting.NumericRange is { } maxRange ? NativeBound(maxRange.MaxValue, maxRange.Units) : uint.MaxValue)));

        rust.Should().BeEquivalentTo(desktop);
    }

    private static long NativeBound(int bound, string? units) => units?.ToLowerInvariant() switch
    {
        "minutes" => (long)bound * 60,
        "hours" => (long)bound * 3600,
        _ => bound
    };

    private sealed record Rule(string Id, Guid Subgroup, Guid Setting, bool Ac, bool Dc, long Min, long Max);
}
