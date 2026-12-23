using System.Runtime.InteropServices;
using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Native;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public class RustPowerPlanReaderTests
{
    [Fact]
    public async Task PackagedRustReaderAgreesWithWindowsAndFeedsTheApplicationInventory()
    {
        var result = PowerProf.PowerGetActiveScheme(IntPtr.Zero, out var pointer);
        result.Should().Be(0);
        Guid windowsActive;
        try { windowsActive = Marshal.PtrToStructure<Guid>(pointer); }
        finally { PowerProf.LocalFree(pointer); }

        RustPowerPlanReader.TryReadActiveScheme(out var rustActive, out var status).Should().BeTrue();
        status.Should().Be(0);
        rustActive.Should().Be(windowsActive);

        var nativePlans = RustPowerPlanReader.TryReadPlans();
        nativePlans.Should().NotBeNull().And.NotBeEmpty();
        nativePlans!.Should().ContainSingle(plan => plan.IsActive && plan.Guid == windowsActive.ToString());
        nativePlans.Should().OnlyContain(plan => !string.IsNullOrWhiteSpace(plan.Name));

        var service = new PowerSettingsQueryService(Mock.Of<ILogService>());
        var appPlans = await service.GetAvailablePowerPlansAsync();
        appPlans.Should().BeEquivalentTo(nativePlans);
        appPlans[0].IsActive.Should().BeTrue();
    }
}
