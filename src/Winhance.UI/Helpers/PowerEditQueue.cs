namespace Winhance.UI.Helpers;

// All calls and continuations belong to the window dispatcher. Only the
// actual profile write runs on a worker. One task covers the entire burst.
internal sealed class PowerEditQueue(Func<Task> save, TimeProvider? clock = null)
{
    private readonly TimeProvider _clock = clock ?? TimeProvider.System;
    private CancellationTokenSource? _delay;
    private Task? _worker;
    private bool _pending, _immediate;
    private long _lastEdit;

    public Task Enqueue(bool numeric)
    {
        _pending = true;
        _lastEdit = _clock.GetTimestamp();
        if (!numeric) Flush();
        if (_worker == null || _worker.IsCompleted) _worker = RunAsync();
        return _worker;
    }

    public Task Flush()
    {
        if (_pending)
        {
            _immediate = true;
            _delay?.Cancel();
        }
        return _worker ?? Task.CompletedTask;
    }

    private async Task RunAsync()
    {
        await Task.Yield();
        while (_pending)
        {
            while (!_immediate)
            {
                var remaining = TimeSpan.FromMilliseconds(180) - _clock.GetElapsedTime(_lastEdit);
                if (remaining <= TimeSpan.Zero) break;
                using var delay = new CancellationTokenSource();
                _delay = delay;
                try { await Task.Delay(remaining, _clock, delay.Token); }
                catch (OperationCanceledException) when (delay.IsCancellationRequested) { }
                finally { _delay = null; }
            }
            _pending = _immediate = false;
            await save();
        }
    }
}
