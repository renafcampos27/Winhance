using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Events;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.UI.Helpers;
using Xunit;

namespace Winhance.UI.Tests.Helpers;

public class DisplayRefreshMonitorTests
{
    [Fact]
    public async Task MonitorArrivalQueuesOneDelayedVerificationAndStopsAfterConfirmation()
    {
        using var f = new Fixture();
        f.Plan(Fixture.PlanA);
        await Flush();
        f.Monitor.MonitorArrived();
        var first = f.Clock.Active!;
        f.Monitor.MonitorArrived();
        f.Clock.Active.Should().BeSameAs(first);
        first.Fire();
        await Flush();
        f.Calls.Should().Be(2);
        f.Clock.Active.Should().BeNull();
        f.Monitor.Dispose();
        f.Monitor.MonitorArrived();
        f.Clock.Active.Should().BeNull();
    }

    [Fact]
    public async Task StartupStopsAtFirstMatchAndDoesNotReadAgainAfterExternalRateChange()
    {
        using var f = new Fixture();
        f.Monitor.BeginStartupVerification();
        f.Calls.Should().Be(0);
        var timer = f.Clock.Active!;
        timer.Due.Should().Be(TimeSpan.FromSeconds(5));
        timer.Period.Should().Be(Timeout.InfiniteTimeSpan);
        timer.Fire(); await Flush();
        f.Calls.Should().Be(1); f.CurrentHz.Should().Be(60);
        f.Clock.Active.Should().BeNull();
        f.CurrentHz = 144;
        for (int i = 0; i < 20; i++) { timer.FireEvenIfDisposed(); f.Plan(Fixture.PlanA); }
        await Flush();
        f.Calls.Should().Be(1); f.CurrentHz.Should().Be(144); // No watchdog after confirmation.
    }
    [Fact]
    public async Task OnlyGenuinePlanChangesRearmVerification()
    {
        using var f = new Fixture();
        f.Plan(Fixture.PlanA); await Flush();
        f.Calls.Should().Be(1);
        f.Plan(Fixture.PlanA.ToUpperInvariant()); await Flush();
        f.Calls.Should().Be(1);
        f.Plan(Fixture.PlanB); await Flush();
        f.Calls.Should().Be(2); f.CurrentHz.Should().Be(144);
        f.Plan(Fixture.PlanB); await Flush();
        f.Calls.Should().Be(2);
        f.Plan(Fixture.PlanA); await Flush();
        f.Calls.Should().Be(3); f.CurrentHz.Should().Be(60);
    }
    [Fact]
    public async Task ConfirmedSaveCancelsPendingStartupAndDoesNotPerformAnotherRead()
    {
        using var f = new Fixture();
        f.Monitor.BeginStartupVerification();
        var startup = f.Clock.Active!;
        f.Save(Fixture.PlanA, new(true, true, 1));
        startup.Disposed.Should().BeTrue();
        startup.FireEvenIfDisposed(); f.Plan(Fixture.PlanA); await Flush();
        f.Calls.Should().Be(0); f.Clock.Active.Should().BeNull();
        f.Save(Fixture.PlanA, new(false, true, Error: "Temporary failure"));
        f.Clock.Active!.Fire(); await Flush();
        f.Calls.Should().Be(1); f.Clock.Active.Should().BeNull();
    }
    [Fact]
    public async Task InactiveOrUnsavedChoiceDoesNotCancelActivePlanVerification()
    {
        using var f = new Fixture();
        f.Monitor.BeginStartupVerification();
        var startup = f.Clock.Active!;
        f.Save(Fixture.PlanB, new(true, true));
        f.Save(Fixture.PlanA, new(false, false));
        startup.Disposed.Should().BeFalse();
        startup.Fire(); await Flush();
        f.Calls.Should().Be(1);
    }
    [Fact]
    public async Task RetriesStopAsSoonAsAMatchIsConfirmed()
    {
        using var f = new Fixture();
        f.Results.Enqueue(new(false, false, Error: "Driver not ready"));
        f.Results.Enqueue(new(true, false, 1));
        f.Plan(Fixture.PlanA); await Flush();
        f.Clock.Active!.Due.Should().Be(TimeSpan.FromSeconds(5));
        f.Clock.Active.Fire(); await Flush();
        f.Calls.Should().Be(2); f.Clock.Active.Should().BeNull(); f.Errors.Should().BeEmpty();
        foreach (var timer in f.Clock.All) timer.FireEvenIfDisposed();
        await Flush(); f.Calls.Should().Be(2);
    }
    [Fact]
    public async Task MissingMonitorIsPendingRatherThanAConfirmedMatch()
    {
        using var f = new Fixture();
        f.Results.Enqueue(new(true, false, Pending: true));
        f.Plan(Fixture.PlanA); await Flush();
        f.Calls.Should().Be(1); f.Clock.Active.Should().NotBeNull();
        f.Clock.Active!.Fire(); await Flush();
        f.Calls.Should().Be(2); f.Clock.Active.Should().BeNull();
    }
    [Fact]
    public async Task VerifiedScreenWithAnAbsentProfileDoesNotRetryOrWarn()
    {
        using var f = new Fixture();
        f.Results.Enqueue(new(true, false, 1, Pending: true));
        f.Plan(Fixture.PlanA); await Flush();
        f.Clock.Active.Should().BeNull();
        f.Monitor.HasPendingConfirmation.Should().BeFalse();
        f.Plan(Fixture.PlanA); await Flush();
        f.Calls.Should().Be(1);
        f.Monitor.MonitorArrived();
        f.Save(Fixture.PlanA, new(true, true, 1, Pending: true));
        f.Clock.Active.Should().BeNull();
        f.Errors.Should().BeEmpty();
    }

    [Fact]
    public async Task DisconnectedAcrossRestartsWaitsQuietlyUntilReconnected()
    {
        for (var restart = 0; restart < 2; restart++)
        {
            using var f = new Fixture();
            for (var i = 0; i < 3; i++) f.Results.Enqueue(new(true, false, Pending: true));
            f.Monitor.BeginStartupVerification();
            for (var i = 0; i < 3; i++) { f.Clock.Active!.Fire(); await Flush(); }
            f.Monitor.HasPendingConfirmation.Should().BeFalse();
            f.Clock.Active.Should().BeNull();
            f.Plan(Fixture.PlanA); await Flush();
            f.Calls.Should().Be(3);
            f.Errors.Should().BeEmpty();
            f.Monitor.MonitorArrived();
            f.Clock.Active!.Fire(); await Flush();
            f.Calls.Should().Be(4);
            f.Clock.Active.Should().BeNull();
        }
    }

    [Fact]
    public async Task MissingDisplayCannotHideAConnectedDriverFailure()
    {
        using var f = new Fixture();
        for (var i = 0; i < 3; i++)
            f.Results.Enqueue(new(false, false, 1, Error: "Driver rejected 60 Hz", Pending: true));
        f.Plan(Fixture.PlanA); await Flush();
        for (var i = 0; i < 2; i++) { f.Clock.Active!.Fire(); await Flush(); }
        f.Errors.Should().Equal("Driver rejected 60 Hz");
        f.Clock.Active.Should().BeNull();
    }

    [Fact]
    public async Task PermanentFailuresHaveABoundedBudgetAndNoPeriodicTimer()
    {
        using var f = new Fixture();
        for (int i = 0; i < 3; i++) f.Results.Enqueue(new(false, false, Error: "Driver rejected the mode"));
        f.Plan(Fixture.PlanA); await Flush();
        f.Clock.Active!.Fire(); await Flush();
        f.Clock.Active!.Due.Should().Be(TimeSpan.FromSeconds(10));
        f.Clock.Active.Fire(); await Flush();
        f.Calls.Should().Be(3); f.Clock.Active.Should().BeNull(); f.Errors.Should().ContainSingle();
        foreach (var timer in f.Clock.All) timer.FireEvenIfDisposed();
        f.Plan(Fixture.PlanA); await Flush(); f.Calls.Should().Be(3);
        f.Plan(Fixture.PlanB); await Flush(); f.Calls.Should().Be(4);
    }
    [Fact]
    public async Task OldCompletionCannotConfirmANewerPlanAndApplicationsDoNotOverlap()
    {
        using var f = new Fixture();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        int running = 0, max = 0;
        f.Service.Setup(s => s.ApplyActiveAsync()).Returns(async () =>
        {
            int call = ++f.Calls;
            max = Math.Max(max, Interlocked.Increment(ref running));
            if (call == 1) { entered.SetResult(); await release.Task; }
            Interlocked.Decrement(ref running);
            return call == 2 ? new(false, false, Error: "New plan not ready") : new(true, false, 1);
        });
        f.Plan(Fixture.PlanA); await entered.Task.WaitAsync(TimeSpan.FromSeconds(5));
        f.Plan(Fixture.PlanB); release.SetResult(); await Flush();
        f.Calls.Should().Be(2); f.Clock.Active.Should().NotBeNull();
        f.Clock.Active!.Fire(); await Flush();
        f.Calls.Should().Be(3); max.Should().Be(1); f.Clock.Active.Should().BeNull();
    }
    [Fact]
    public async Task SavedConfirmationSupersedesAnOlderFailedCompletion()
    {
        using var f = new Fixture();
        var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        f.Service.Setup(s => s.ApplyActiveAsync()).Returns(async () =>
        { f.Calls++; entered.SetResult(); await release.Task; return new(false, false, Error: "Old failure"); });
        f.Plan(Fixture.PlanA); await entered.Task.WaitAsync(TimeSpan.FromSeconds(5));
        f.Save(Fixture.PlanA, new(true, true, 1));
        release.SetResult(); await Flush();
        f.Calls.Should().Be(1); f.Clock.Active.Should().BeNull(); f.Errors.Should().BeEmpty();
    }
    [Fact]
    public async Task NativeRegistrationUsesOneStartupCycleAndDisposalCancelsPendingWork()
    {
        using var f = new Fixture();
        f.Monitor.Start(); // Registers Windows power notifications; service is mocked, no real Hz changes.
        await Flush(); f.Calls.Should().Be(0); f.Errors.Should().BeEmpty();
        f.Clock.Active!.Fire(); await Flush();
        f.Calls.Should().Be(1);
        f.Plan(Fixture.PlanB); await Flush();
        f.Monitor.Dispose();
        f.Plan(Fixture.PlanA); foreach (var timer in f.Clock.All) timer.FireEvenIfDisposed();
        await Flush(); f.Calls.Should().Be(2);
        f.PlanToken.Verify(t => t.Dispose(), Times.Once); f.SaveToken.Verify(t => t.Dispose(), Times.Once);
    }
    private static Task Flush() => App.FlushPowerSavesAsync().WaitAsync(TimeSpan.FromSeconds(5));
    private sealed class Fixture : IDisposable
    {
        public const string PlanA = "c51adc05-52c5-4ab1-ba65-74dde71bf717", PlanB = "381b4222-f694-41f0-9685-ff5bb260df2e";
        public readonly Mock<IDisplayRefreshService> Service = new();
        public readonly Mock<ISubscriptionToken> PlanToken = new(), SaveToken = new();
        public readonly ManualClock Clock = new();
        public readonly List<string> Errors = new();
        public readonly Queue<DisplayRefreshResult> Results = new();
        public readonly DisplayRefreshMonitor Monitor;
        public int Calls, CurrentHz = 144;
        private string _active = PlanA;
        private Action<PowerPlanChangedEvent> _planChanged = null!;
        private Action<DisplayRefreshProfileSavedEvent> _saved = null!;
        public Fixture()
        {
            var events = new Mock<IEventBus>();
            events.Setup(e => e.Subscribe(It.IsAny<Action<PowerPlanChangedEvent>>()))
                .Callback<Action<PowerPlanChangedEvent>>(handler => _planChanged = handler).Returns(PlanToken.Object);
            events.Setup(e => e.Subscribe(It.IsAny<Action<DisplayRefreshProfileSavedEvent>>()))
                .Callback<Action<DisplayRefreshProfileSavedEvent>>(handler => _saved = handler).Returns(SaveToken.Object);
            Service.Setup(s => s.ApplyActiveAsync()).Returns(() =>
            {
                Calls++;
                var result = Results.Count > 0 ? Results.Dequeue() : new DisplayRefreshResult(true, false, 1);
                if (result.Success && !result.Pending) CurrentHz = _active == PlanA ? 60 : 144;
                return Task.FromResult(result);
            });
            Monitor = new(Service.Object, events.Object, Mock.Of<ILogService>(), error => Errors.Add(error), () => _active, Clock);
        }
        public void Plan(string plan) { _active = plan; _planChanged(new() { NewPlanGuid = plan }); }
        public void Save(string plan, DisplayRefreshResult result) => _saved(new(plan, result));
        public void Dispose() => Monitor.Dispose();
    }
    private sealed class ManualClock : TimeProvider
    {
        private readonly List<ManualTimer> _timers = new();
        public ManualTimer[] All { get { lock (_timers) return _timers.ToArray(); } }
        public ManualTimer? Active => All.LastOrDefault(t => !t.Disposed);
        public override ITimer CreateTimer(TimerCallback callback, object? state, TimeSpan dueTime, TimeSpan period)
        {
            var timer = new ManualTimer(callback, state, dueTime, period);
            lock (_timers) _timers.Add(timer);
            return timer;
        }
    }
    private sealed class ManualTimer(TimerCallback callback, object? state, TimeSpan due, TimeSpan period) : ITimer
    {
        public volatile bool Disposed;
        public TimeSpan Due => due;
        public TimeSpan Period => period;
        public void Fire() { if (!Disposed) callback(state); }
        public void FireEvenIfDisposed() => callback(state);
        public bool Change(TimeSpan dueTime, TimeSpan nextPeriod) => !Disposed;
        public void Dispose() => Disposed = true;
        public ValueTask DisposeAsync() { Dispose(); return ValueTask.CompletedTask; }
    }
}
