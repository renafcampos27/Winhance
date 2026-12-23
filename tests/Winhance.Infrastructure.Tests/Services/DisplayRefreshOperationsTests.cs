using System.Runtime.InteropServices;
using FluentAssertions;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;
using Xunit.Abstractions;

namespace Winhance.Infrastructure.Tests.Services;

public class DisplayRefreshOperationsTests(ITestOutputHelper output)
{
    [Fact] public void CurrentRateCheckDoesNotEnumerateSupportedModes()
    {
        var api = new FakeApi();
        var actual = new DisplayRefreshOperations(api).GetCurrentDisplays().Single();
        actual.CurrentHz.Should().Be(60);
        actual.SupportedHz.Should().BeEmpty();
        api.CurrentReads.Should().Be(1); api.FullReads.Should().Be(0); api.Changes.Should().BeEmpty();
    }
    [Fact] public void WindowsLayoutAndReadOnlyEnumerationAreValid()
    {
        Marshal.SizeOf<DisplayMode>().Should().Be(220);
        var monitors = new DisplayRefreshOperations().GetDisplays(); // Read and validate modes without applying them.
        foreach (var monitor in monitors)
        {
            monitor.MonitorId.Should().NotBeNullOrWhiteSpace();
            monitor.Width.Should().BeGreaterThan(0); monitor.Height.Should().BeGreaterThan(0);
            monitor.SupportedHz.Should().OnlyContain(hz => hz > 1);
            output.WriteLine($"{monitor.Name}: {monitor.Width}x{monitor.Height}, current {monitor.CurrentHz} Hz, supported [{string.Join(",", monitor.SupportedHz)}]");
        }
        output.WriteLine($"Read {monitors.Count} independently controllable monitors. No display writes executed.");
    }
    [Fact] public void AvailableRatesPreserveResolutionOrientationDepthAndExcludeDefaultSentinels()
    {
        var api = new FakeApi();
        var wrongResolution = api.Original; wrongResolution.Width = 1920; wrongResolution.Frequency = 240;
        var rotated = api.Original; rotated.Orientation = 1; rotated.Frequency = 120;
        var depth = api.Original; depth.BitsPerPixel = 16; depth.Frequency = 75;
        var sentinel = api.Original; sentinel.Frequency = 1;
        api.Modes.AddRange(new[] { wrongResolution, rotated, depth, sentinel, api.Original });
        new DisplayRefreshOperations(api).GetDisplays().Single().SupportedHz.Should().Equal(60, 144);
        api.Changes.Should().BeEmpty();
    }
    [Fact] public void SupportedChangeTestsFirstAndVerifiesActualRateWithNoGeometryChange()
    {
        var api = new FakeApi();
        new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 144).Success.Should().BeTrue();
        api.Changes.Select(c => c.Test).Should().Equal(true, false);
        api.Changes.Should().OnlyContain(c => c.Mode.Width == 2560 && c.Mode.Height == 1440 && c.Mode.Fields == 0x00400000);
        api.Current.Frequency.Should().Be(144);
    }
    [Theory]
    [InlineData(0, true)]
    [InlineData(-2, false)]
    public void SixtyHertzWithDifferentScalingFlagsIsListedOnlyIfWindowsAcceptsIt(int testCode, bool available)
    {
        var api = new FakeApi { TestCode = testCode };
        api.Current.Frequency = 144;
        var sixty = api.Modes[0];
        sixty.FixedOutput = 2;
        api.Modes[0] = sixty;
        var operations = new DisplayRefreshOperations(api);

        operations.GetDisplays().Single().SupportedHz.Contains(60).Should().Be(available);
        var request = api.Changes.Should().ContainSingle().Which;
        request.Test.Should().BeTrue();
        request.Mode.Fields.Should().Be(0x00400000);
        request.Mode.FixedOutput.Should().Be(api.Current.FixedOutput);
        api.Current.Frequency.Should().Be(144);
    }
    [Fact] public void DriverTestFailureDoesNotApplyAnyDisplayChange()
    {
        var api = new FakeApi { TestCode = -2 };
        var result = new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 144);
        result.Success.Should().BeFalse(); api.Changes.Should().ContainSingle().Which.Test.Should().BeTrue();
        api.Current.Frequency.Should().Be(60);
    }
    [Fact] public void FalseDriverSuccessRollsBackAndDoesNotClaimApplied()
    {
        var api = new FakeApi { IgnoreRequestedRate = true };
        var result = new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 144);
        result.Success.Should().BeFalse(); result.ErrorMessage.Should().Contain("previous display mode was restored");
        api.Changes.Should().HaveCount(3); api.Current.Frequency.Should().Be(60);
    }
    [Fact] public void DriverChangingResolutionIsDetectedAndRolledBack()
    {
        var api = new FakeApi { ChangeResolution = true };
        var result = new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 144);
        result.Success.Should().BeFalse(); api.Current.Width.Should().Be(2560); api.Current.Frequency.Should().Be(60);
    }
    [Fact] public void MissingMonitorAndUnsupportedRateNeverReachNativeChange()
    {
        var api = new FakeApi();
        var service = new DisplayRefreshOperations(api);
        service.SetRefreshRate("disconnected", 144).Success.Should().BeFalse();
        service.SetRefreshRate("monitor-A", 240).Success.Should().BeFalse();
        api.Changes.Should().BeEmpty();
    }
    [Fact] public void AlreadyCorrectRateDoesNotResetOrWriteTheDisplay()
    {
        var api = new FakeApi();
        new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 60).Success.Should().BeTrue();
        api.Changes.Should().BeEmpty();
    }
    [Fact]
    public void ReassignedAdapterAfterModeTestNeverReceivesTheWrite()
    {
        var api = new FakeApi { Reassigned = true };
        new DisplayRefreshOperations(api).SetRefreshRate("monitor-A", 144).Success.Should().BeFalse();
        api.Changes.Should().ContainSingle().Which.Test.Should().BeTrue();
    }

    private sealed class FakeApi : IDisplayModeApi
    {
        public DisplayMode Original = MakeMode(60);
        public DisplayMode Current = MakeMode(60);
        public List<DisplayMode> Modes = new() { MakeMode(60), MakeMode(144) };
        public int TestCode;
        public int CurrentReads, FullReads;
        public bool IgnoreRequestedRate, ChangeResolution, Reassigned;
        public List<(DisplayMode Mode, bool Test)> Changes = new();
        public IReadOnlyList<DisplayModeState> ReadDisplays()
        { FullReads++; return new[] { new DisplayModeState("monitor-A", "DISPLAY1", "Main", Current, Modes) }; }
        public IReadOnlyList<DisplayModeState> ReadCurrentDisplays()
        { CurrentReads++; return new[] { new DisplayModeState("monitor-A", Reassigned ? "DISPLAY2" : "DISPLAY1", "Main", Current, Array.Empty<DisplayMode>()) }; }
        public int Change(string deviceName, DisplayMode mode, bool testOnly)
        {
            Changes.Add((mode, testOnly));
            if (testOnly) return TestCode;
            if (mode.Frequency == 144 && IgnoreRequestedRate) return 0;
            Current = mode;
            if (mode.Frequency == 144 && ChangeResolution) Current.Width = 1920;
            return 0;
        }
        private static DisplayMode MakeMode(uint hz)
        { var mode = DisplayMode.Create(); mode.Width = 2560; mode.Height = 1440; mode.BitsPerPixel = 32; mode.Frequency = hz; return mode; }
    }
}
