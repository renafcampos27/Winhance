using System.Runtime.InteropServices;
using Winhance.Core.Features.Common.Events;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.UI.Helpers;

/// <summary>One confirmation cycle per startup, changed plan or saved choice. No ongoing polling.</summary>
internal sealed class DisplayRefreshMonitor : IDisposable
{
    private readonly IDisplayRefreshService _service;
    private readonly ILogService _log;
    private readonly Action<string> _report;
    private readonly Func<string?> _activePlan;
    private readonly TimeProvider _time;
    private readonly NotificationCallback _callback;
    private readonly MonitorCallback _monitorCallback;
    private readonly IDisposable _planSubscription;
    private readonly IDisposable? _saveSubscription;
    private readonly object _sync = new();
    private ITimer? _retry;
    private IntPtr _registration, _recipient, _monitorRegistration;
    private long _generation;
    private int _attempts;
    private string? _plan;
    private bool _hasPlan, _cycleActive, _queued, _running, _disposed;

    public DisplayRefreshMonitor(IDisplayRefreshService service, IEventBus events, ILogService log, Action<string> report,
        Func<string?>? activePlan = null, TimeProvider? timeProvider = null)
    {
        _service = service; _log = log; _report = report;
        _activePlan = activePlan ?? (() => null); _time = timeProvider ?? TimeProvider.System;
        _callback = (_, _, _) => { NotifyPlanChanged(_activePlan()); return 0; };
        _monitorCallback = (_, _, action, _, _) =>
        {
            if (action == 0) MonitorArrived(); // CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
            return 0;
        };
        _planSubscription = events.Subscribe<PowerPlanChangedEvent>(e => NotifyPlanChanged(e.NewPlanGuid));
        _saveSubscription = events.Subscribe<DisplayRefreshProfileSavedEvent>(Saved);
    }
    internal bool HasPendingConfirmation { get { lock (_sync) return _cycleActive; } }

    public void Start(bool verifyAtStartup = true)
    {
        if (verifyAtStartup) BeginStartupVerification();
        else
        {
            lock (_sync)
            {
                _plan = _activePlan();
                _hasPlan = !string.IsNullOrWhiteSpace(_plan);
            }
        }
        var filter = new MonitorFilter
        {
            Size = (uint)Marshal.SizeOf<MonitorFilter>(),
            ClassGuid = new Guid("e6f07b5f-ee97-4a90-b076-33f57bf4eaa7")
        };
        var status = CM_Register_Notification(ref filter, IntPtr.Zero, _monitorCallback, out _monitorRegistration);
        if (status != 0) _log.LogWarning($"[DisplayRefresh] Monitor notifications unavailable: {status}");
        var parameters = new SubscribeParameters { Callback = Marshal.GetFunctionPointerForDelegate(_callback) };
        _recipient = Marshal.AllocHGlobal(Marshal.SizeOf<SubscribeParameters>());
        Marshal.StructureToPtr(parameters, _recipient, false);
        var setting = new Guid("31f9f286-5084-42fe-b720-2b0264993763");
        var code = PowerSettingRegisterNotification(ref setting, 2, _recipient, out _registration);
        if (code != 0)
        {
            _log.LogWarning($"[DisplayRefresh] Windows power notifications unavailable: {code}");
            _report($"Windows power notifications unavailable (code {code}); changes made outside Winhance cannot be detected.");
        }
    }
    internal void BeginStartupVerification() => Begin(_activePlan(), TimeSpan.FromSeconds(5));
    internal void MonitorArrived()
    {
        lock (_sync)
        {
            if (_disposed || _cycleActive || !_hasPlan) return;
            Begin(_plan, TimeSpan.FromMilliseconds(1500), force: true);
        }
    }
    private void NotifyPlanChanged(string? plan)
    {
        // Repeated native/app notifications for the same scheme must not read the display again.
        Begin(string.IsNullOrWhiteSpace(plan) ? _activePlan() : plan, TimeSpan.Zero);
    }
    private static bool Same(string? a, string? b) => string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
    private void Saved(DisplayRefreshProfileSavedEvent saved)
    {
        if (!saved.Result.Saved || !Same(saved.PlanGuid, _activePlan())) return;
        if (saved.Result.Success && saved.Result.AppliedCount > 0)
        {
            lock (_sync)
            {
                if (_disposed) return;
                _generation++; _plan = saved.PlanGuid; _hasPlan = true;
                _cycleActive = _queued = false;
                CancelRetry();
            }
            _log.LogInformation("[DisplayRefresh] Connected displays confirmed after save; automatic checks stopped.");
        }
        else Begin(saved.PlanGuid, TimeSpan.FromSeconds(5), force: true);
    }
    private void Begin(string? plan, TimeSpan delay, bool force = false)
    {
        lock (_sync)
        {
            if (_disposed || (!force && _hasPlan && Same(_plan, plan))) return;
            _plan = plan; _hasPlan = true; _cycleActive = true; _attempts = 0;
            _generation++; _queued = false; CancelRetry();
            if (delay > TimeSpan.Zero) Schedule(delay, _generation);
            else Queue();
        }
    }
    private void Schedule(TimeSpan delay, long generation)
    {
        CancelRetry();
        _retry = _time.CreateTimer(_ =>
        {
            lock (_sync)
            {
                if (_disposed || !_cycleActive || generation != _generation) return;
                CancelRetry(); Queue();
            }
        }, null, delay, Timeout.InfiniteTimeSpan);
    }
    private void CancelRetry() { _retry?.Dispose(); _retry = null; }
    private void Queue()
    {
        _queued = true;
        if (_running) return;
        _running = true;
        App.TrackPowerSave(Task.Run(RunAsync));
    }
    private async Task RunAsync()
    {
        while (true)
        {
            long generation;
            int attempt;
            lock (_sync)
            {
                if (_disposed || !_queued) { _running = false; return; }
                _queued = false; generation = _generation; attempt = ++_attempts;
            }
            DisplayRefreshResult result;
            try { result = await _service.ApplyActiveAsync(); }
            catch (Exception ex)
            {
                _log.LogError("[DisplayRefresh] Verification failed", ex);
                result = new(false, false, Error: ex.Message);
            }
            string? error = null;
            lock (_sync)
            {
                // A save, plan change or shutdown supersedes an older completion.
                if (_disposed || generation != _generation) continue;
                // A saved display may be unplugged. Once the connected targets
                // match, wait for a monitor arrival instead of checking them again.
                if (result.Success && (!result.Pending || result.AppliedCount > 0))
                {
                    _cycleActive = false; CancelRetry();
                    _log.LogInformation($"[DisplayRefresh] Verified {result.AppliedCount} connected displays; automatic checks stopped.");
                }
                else if (attempt < 3)
                    Schedule(TimeSpan.FromSeconds(attempt == 1 ? 5 : 10), generation);
                else
                {
                    _cycleActive = false; CancelRetry();
                    if (result.Success && result.Pending)
                        _log.LogInformation("[DisplayRefresh] No saved display available; waiting for a monitor arrival or plan change.");
                    else
                        error = result.Error ?? "Windows could not confirm the requested refresh rate.";
                }
            }
            if (error != null) _report(error);
        }
    }
    public void Dispose()
    {
        lock (_sync)
        {
            if (_disposed) return;
            _disposed = true; _generation++; _cycleActive = _queued = false; CancelRetry();
        }
        _planSubscription.Dispose(); _saveSubscription?.Dispose();
        if (_monitorRegistration != IntPtr.Zero)
        {
            CM_Unregister_Notification(_monitorRegistration);
            _monitorRegistration = IntPtr.Zero;
        }
        if (_registration != IntPtr.Zero) { PowerSettingUnregisterNotification(_registration); _registration = IntPtr.Zero; }
        if (_recipient != IntPtr.Zero) { Marshal.FreeHGlobal(_recipient); _recipient = IntPtr.Zero; }
        GC.KeepAlive(_callback);
        GC.KeepAlive(_monitorCallback);
    }
    // CM_NOTIFY_FILTER contains four DWORDs and a union sized for WCHAR InstanceId[200].
    [StructLayout(LayoutKind.Explicit, Size = 416)]
    private struct MonitorFilter
    {
        [FieldOffset(0)] public uint Size;
        [FieldOffset(16)] public Guid ClassGuid;
    }
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint MonitorCallback(IntPtr notification, IntPtr context, uint action, IntPtr data, uint size);
    [DllImport("cfgmgr32.dll")]
    private static extern uint CM_Register_Notification(ref MonitorFilter filter, IntPtr context, MonitorCallback callback, out IntPtr notification);
    [DllImport("cfgmgr32.dll")]
    private static extern uint CM_Unregister_Notification(IntPtr notification);
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    private delegate uint NotificationCallback(IntPtr context, uint type, IntPtr setting);
    [StructLayout(LayoutKind.Sequential)] private struct SubscribeParameters { public IntPtr Callback, Context; }
    [DllImport("powrprof.dll")] private static extern uint PowerSettingRegisterNotification(ref Guid setting, uint flags, IntPtr recipient, out IntPtr registration);
    [DllImport("powrprof.dll")] private static extern uint PowerSettingUnregisterNotification(IntPtr registration);
}
