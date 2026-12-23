using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;
using Winhance.Core.Features.Common.Models;

namespace Winhance.UI.Helpers;

/// <summary>A native notification icon with a minimal fixed menu; no elevated command interpreter.</summary>
internal sealed class ResidentTray : IDisposable
{
    private const uint Callback = 0x8001;
    private readonly WindowProcedure _procedure;
    private readonly string _className = "WinhanceTray" + Guid.NewGuid().ToString("N");
    private readonly IntPtr _instance = GetModuleHandle(null);
    private readonly DispatcherQueue _dispatcher;
    private readonly Action _show, _exit;
    private readonly string _openText, _exitText;
    private readonly Func<Task<IReadOnlyList<TrayPowerPlan>>> _getPlans;
    private readonly Func<string, Task<OperationResult>> _activatePlan;
    private readonly string _powerTitle, _activatedText;
    private bool _menuOpening, _switching;
    private string _tip = "Winhance";
    private readonly uint _taskbarCreated = RegisterWindowMessage("TaskbarCreated");
    private IntPtr _window, _icon;
    private bool _disposed;

    public ResidentTray(DispatcherQueue dispatcher, Action show, Action exit, string openText, string exitText,
        Func<Task<IReadOnlyList<TrayPowerPlan>>> getPlans, Func<string, Task<OperationResult>> activatePlan,
        string powerTitle, string activatedText)
    {
        _dispatcher = dispatcher; _show = show; _exit = exit; _procedure = HandleMessage; _openText = openText; _exitText = exitText;
        _getPlans = getPlans; _activatePlan = activatePlan; _powerTitle = powerTitle; _activatedText = activatedText;
        var windowClass = new WindowClass { Procedure = _procedure, Instance = _instance, ClassName = _className };
        if (RegisterClass(ref windowClass) == 0) throw new InvalidOperationException("Could not register the notification window.");
        _window = CreateWindowEx(0, _className, "Winhance notification area", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, _instance, IntPtr.Zero);
        if (_window == IntPtr.Zero) { UnregisterClass(_className, _instance); throw new InvalidOperationException("Could not create the notification window."); }
        ExtractIconEx(Environment.ProcessPath!, 0, out _icon, IntPtr.Zero, 1);
        if (_icon == IntPtr.Zero) _icon = CopyIcon(LoadIcon(IntPtr.Zero, new IntPtr(32512)));
        if (!AddIcon()) { Dispose(); throw new InvalidOperationException("Could not create the notification icon."); }
    }
    private NotificationIcon Data() => new() { Size = (uint)Marshal.SizeOf<NotificationIcon>(), Window = _window,
        Id = 1, Flags = 7, CallbackMessage = Callback, Icon = _icon, Tip = _tip, Info = "", InfoTitle = "" };
    private bool AddIcon() { var data = Data(); return ShellNotifyIcon(0, ref data); }
    private IntPtr HandleMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam)
    {
        if (message == _taskbarCreated && !_disposed) { AddIcon(); return IntPtr.Zero; }
        if (message == Callback)
        {
            if (lParam.ToInt64() == 0x203) _dispatcher.TryEnqueue(() => _show());
            if (lParam.ToInt64() == 0x205)
            {
                if (!_menuOpening && !_disposed)
                {
                    GetCursorPos(out var point);
                    _dispatcher.TryEnqueue(() => OpenMenuAsync(point));
                }
            }
            return IntPtr.Zero;
        }
        return DefWindowProc(window, message, wParam, lParam);
    }
    private async void OpenMenuAsync(Point point)
    {
        if (_menuOpening || _disposed) return;
        _menuOpening = true;
        try
        {
            var plans = await _getPlans().WaitAsync(TimeSpan.FromSeconds(5));
            _dispatcher.TryEnqueue(() =>
            {
                try { if (!_disposed) ShowMenu(plans, point); }
                finally { _menuOpening = false; }
            });
        }
        catch (Exception ex)
        {
            _dispatcher.TryEnqueue(() => { _menuOpening = false; Notify(ex.Message, false); });
        }
    }

    private void ShowMenu(IReadOnlyList<TrayPowerPlan> plans, Point point)
    {
        var activeName = plans.FirstOrDefault(plan => plan.IsActive)?.Name;
        var tip = activeName == null ? "Winhance" : "Winhance - " + activeName;
        _tip = tip[..Math.Min(127, tip.Length)];
        var tooltip = Data(); tooltip.Flags = 4; ShellNotifyIcon(1, ref tooltip);
        var menu = CreatePopupMenu();
        try
        {
            AppendMenu(menu, 1, 0, _powerTitle);
            foreach (var plan in plans)
            {
                var flags = (plan.IsActive ? 8u : 0u) | (!plan.IsAvailable || _switching ? 1u : 0u);
                AppendMenu(menu, flags, (uint)(100 + plan.Slot), plan.Name.Replace("&", "&&"));
            }
            AppendMenu(menu, 0x800, 0, "");
            AppendMenu(menu, 0, 1, _openText); AppendMenu(menu, 0, 2, _exitText);
            SetForegroundWindow(_window);
            var selected = TrackPopupMenu(menu, 0x102, point.X, point.Y, 0, _window, IntPtr.Zero);
            if (selected == 1) _dispatcher.TryEnqueue(() => _show());
            if (selected == 2) _dispatcher.TryEnqueue(() => _exit());
            var chosen = plans.FirstOrDefault(plan => selected == 100 + plan.Slot && plan.IsAvailable);
            if (chosen != null && !_switching) _dispatcher.TryEnqueue(() => ActivatePlanAsync(chosen));
            PostMessage(_window, 0, IntPtr.Zero, IntPtr.Zero);
        }
        finally { DestroyMenu(menu); }
    }

    private async void ActivatePlanAsync(TrayPowerPlan plan)
    {
        if (_switching || _disposed) return;
        _switching = true;
        try
        {
            var result = await _activatePlan(plan.Guid);
            _dispatcher.TryEnqueue(() =>
            {
                if (result.Success) _tip = ("Winhance - " + plan.Name)[..Math.Min(127, ("Winhance - " + plan.Name).Length)];
                Notify(result.Success ? string.Format(_activatedText, plan.Name) : result.ErrorMessage ?? _powerTitle, result.Success);
            });
        }
        catch (Exception ex) { _dispatcher.TryEnqueue(() => Notify(ex.Message, false)); }
        finally { _dispatcher.TryEnqueue(() => _switching = false); }
    }

    internal void ShowError(string message) => Notify(message, false);

    private void Notify(string message, bool success)
    {
        if (_disposed) return;
        var data = Data(); data.Flags = 0x14;
        data.InfoTitle = _powerTitle[..Math.Min(63, _powerTitle.Length)];
        data.Info = message[..Math.Min(255, message.Length)]; data.InfoFlags = success ? 1u : 3u;
        ShellNotifyIcon(1, ref data);
    }

    public void Dispose()
    {
        if (_disposed) return; _disposed = true;
        var data = Data(); ShellNotifyIcon(2, ref data);
        if (_window != IntPtr.Zero) DestroyWindow(_window);
        if (_icon != IntPtr.Zero) DestroyIcon(_icon);
        UnregisterClass(_className, _instance);
    }
    private delegate IntPtr WindowProcedure(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct WindowClass
    {
        public uint Style; public WindowProcedure Procedure; public int ClassExtra, WindowExtra;
        public IntPtr Instance, Icon, Cursor, Background; public string? MenuName; public string ClassName;
    }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NotificationIcon
    {
        public uint Size; public IntPtr Window; public uint Id, Flags, CallbackMessage; public IntPtr Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Tip;
        public uint State, StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Info;
        public uint TimeoutOrVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string InfoTitle;
        public uint InfoFlags; public Guid Guid; public IntPtr BalloonIcon;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Point { public int X, Y; }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetModuleHandle(string? name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterClassW")] private static extern ushort RegisterClass(ref WindowClass windowClass);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool UnregisterClass(string name, IntPtr instance);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr CreateWindowEx(uint exStyle, string className, string name, uint style, int x, int y, int width, int height, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr DefWindowProc(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern uint RegisterWindowMessage(string message);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "Shell_NotifyIconW")] private static extern bool ShellNotifyIcon(uint message, ref NotificationIcon data);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] private static extern uint ExtractIconEx(string file, int index, out IntPtr large, IntPtr small, uint count);
    [DllImport("user32.dll")] private static extern IntPtr CopyIcon(IntPtr icon);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr LoadIcon(IntPtr instance, IntPtr name);
    [DllImport("user32.dll")] private static extern bool DestroyIcon(IntPtr icon);
    [DllImport("user32.dll")] private static extern IntPtr CreatePopupMenu();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool AppendMenu(IntPtr menu, uint flags, uint id, string text);
    [DllImport("user32.dll")] private static extern bool DestroyMenu(IntPtr menu);
    [DllImport("user32.dll")] private static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern uint TrackPopupMenu(IntPtr menu, uint flags, int x, int y, int reserved, IntPtr window, IntPtr rectangle);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);
}
