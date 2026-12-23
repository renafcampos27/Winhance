using FluentAssertions;
using Winhance.UI.Helpers;
using Xunit;

namespace Winhance.UI.Tests.Helpers;

public class PowerEditQueueTests
{
    [Fact]
    public async Task RapidEditsSaveOnlyFinalZeroAndFlushIsIdempotent()
    {
        int value = 5;
        var saved = new List<int>();
        var queue = new PowerEditQueue(() => { saved.Add(value); return Task.CompletedTask; });
        var worker = queue.Enqueue(true);
        foreach (var edit in new[] { 10, 5, 1, 0 })
        {
            value = edit;
            queue.Enqueue(true).Should().BeSameAs(worker);
        }
        await queue.Flush();
        await queue.Flush();
        saved.Should().Equal(0);
    }

    [Fact]
    public async Task EditsDuringSaveFinishBeforePlanSwitchAndNeverOverlap()
    {
        var start = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var finish = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var writes = new List<int>();
        var value = 5;
        var queue = new PowerEditQueue(async () =>
        {
            writes.Add(value);
            start.TrySetResult();
            await finish.Task;
        });
        var first = queue.Enqueue(false);
        await start.Task.WaitAsync(TimeSpan.FromSeconds(3));
        value = 10;
        queue.Enqueue(true).Should().BeSameAs(first);
        value = 0;
        queue.Enqueue(true).Should().BeSameAs(first);
        var flush = queue.Flush();
        flush.IsCompleted.Should().BeFalse();
        writes.Should().Equal(5);
        finish.SetResult();
        await flush.WaitAsync(TimeSpan.FromSeconds(3));
        writes.Should().Equal(5, 0);
    }

    [Fact]
    public async Task QuietNumericInputSavesWithoutFocusChange()
    {
        var calls = 0;
        var queue = new PowerEditQueue(() => { calls++; return Task.CompletedTask; });
        await queue.Enqueue(true).WaitAsync(TimeSpan.FromSeconds(3));
        calls.Should().Be(1);
    }
}
