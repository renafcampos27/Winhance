using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Hosting;
using Microsoft.UI.Xaml;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Services;
using Winhance.UI.Features.Common.Extensions.DI;
using Winhance.UI.Features.Common.Interfaces;

namespace Winhance.UI;

/// <summary>
/// Provides application-specific behavior to supplement the default Application class.
/// </summary>
public partial class App : Application
{
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<Task, byte> PendingPowerSaves = new();
    internal static void TrackPowerSave(Task task)
    {
        PendingPowerSaves.TryAdd(task, 0);
        _ = task.ContinueWith(completed => { PendingPowerSaves.TryRemove(completed, out _); }, TaskScheduler.Default);
    }
    internal static event Action? PowerFlushRequested;
    internal static async Task FlushPowerSavesAsync()
    {
        PowerFlushRequested?.Invoke();
        while (!PendingPowerSaves.IsEmpty)
        {
            var pending = PendingPowerSaves.Keys.ToArray();
            await Task.WhenAll(pending);
            foreach (var completed in pending) PendingPowerSaves.TryRemove(completed, out _);
        }
    }

    internal static async Task<bool> TryHandOverToRustAsync()
    {
        if (Current is not App app) return false;
        if (Services.GetRequiredService<ITaskProgressService>().IsTaskRunning ||
            Services.GetRequiredService<IInteractiveUserService>().IsOtsElevation) return false;
        await FlushPowerSavesAsync();
        if (Services.GetRequiredService<ITaskProgressService>().IsTaskRunning) return false;
        if (!await Helpers.RustResident.StartAsync(background: false, logon: false,
            resumeConfirmation: app._displayRefreshMonitor?.HasPendingConfirmation == true))
            return false;

        try
        {
            await FlushPowerSavesAsync();
            if (Services.GetRequiredService<ITaskProgressService>().IsTaskRunning)
            {
                await Task.Run(() => Helpers.RustResident.Stop(out _));
                return false;
            }
        }
        catch
        {
            await Task.Run(() => Helpers.RustResident.Stop(out _));
            throw;
        }
        app._displayRefreshMonitor?.Dispose();
        // Disposing the monitor prevents new work. Finish any verification that
        // started between the last flush and disposal before the child takes over.
        try { await FlushPowerSavesAsync(); }
        catch (Exception ex) { app._logService?.LogWarning($"Last resident verification failed: {ex}"); }
        app._tray?.Dispose();
        app.Exit();
        return true;
    }

    private Window? _mainWindow;
    private Winhance.UI.Helpers.ResidentTray? _tray;
    private Winhance.UI.Helpers.DisplayRefreshMonitor? _displayRefreshMonitor;
    public static bool IsResident { get; private set; }
    public static Task<Winhance.Core.Features.Common.Models.OperationResult> RequestExitAsync() =>
        Services.GetRequiredService<IApplicationCloseService>().CheckOperationsAndCloseAsync();
    public static void SetResident(bool enabled)
    {
        if (Current is not App app) return;
        if (enabled && app._tray == null)
            app._tray = new Winhance.UI.Helpers.ResidentTray(Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread(),
                ShowMainWindow, () => _ = RequestExitAsync(),
                Services.GetRequiredService<ILocalizationService>().GetString("Resident_Open"),
                Services.GetRequiredService<ILocalizationService>().GetString("Resident_Exit"),
                () => Task.Run(() => Services.GetRequiredService<ITrayPowerPlanService>().GetMenuAsync()),
                async guid =>
                {
                    await FlushPowerSavesAsync();
                    return await Task.Run(() => Services.GetRequiredService<ITrayPowerPlanService>().ActivateAsync(guid));
                },
                Services.GetRequiredService<ILocalizationService>().GetString("TrayPower_Title"),
                Services.GetRequiredService<ILocalizationService>().GetString("TrayPower_Activated"));
        IsResident = enabled;
        if (!enabled) { app._tray?.Dispose(); app._tray = null; }
    }

    public static void ShowMainWindow()
    {
        if (Current is not App app) return;
        // A second launch can be redirected while OnLaunched awaits logon restoration.
        if (!app._launchReady) { app._windowRequested = true; return; }
        var created = app._mainWindow == null;
        if (created)
        {
            app._mainWindow = new MainWindow();
            app.InitializeTheme();
        }
        app._mainWindow!.AppWindow.Show();
        app._mainWindow.Activate();
        StartupLogger.Log("App", "Main window shown and activated");
        if (created)
            app._mainWindow.DispatcherQueue.TryEnqueue(Microsoft.UI.Dispatching.DispatcherQueuePriority.Low,
                () => (app._mainWindow as MainWindow)?.StartStartupOperations());
    }

    private IHost? _host;
    private ILogService? _logService;
    private bool _launchReady;
    private bool _windowRequested;

    /// <summary>
    /// Gets the main window instance.
    /// </summary>
    public static Window? MainWindow => (Current as App)?._mainWindow;

    /// <summary>
    /// Gets the service provider for dependency injection.
    /// </summary>
    public static IServiceProvider Services => (Current as App)?._host?.Services
        ?? throw new InvalidOperationException("Host not initialized");

    /// <summary>
    /// Initializes the singleton application object.
    /// </summary>
    public App()
    {
        StartupLogger.Log("App", "App constructor starting");
        try
        {
            // Register exception handlers before any UI initialization
            RegisterExceptionHandlers();
            StartupLogger.Log("App", "Exception handlers registered");

            this.InitializeComponent();
            StartupLogger.Log("App", "InitializeComponent completed");
        }
        catch (Exception ex)
        {
            StartupLogger.Log("App", $"App constructor EXCEPTION: {ex}");
            throw;
        }
    }

    /// <summary>
    /// Registers all exception handlers for comprehensive error logging.
    /// </summary>
    private void RegisterExceptionHandlers()
    {
        // AppDomain unhandled exceptions (fatal errors)
        AppDomain.CurrentDomain.UnhandledException += OnAppDomainUnhandledException;

        // WinUI 3 unhandled exceptions (replaces WPF DispatcherUnhandledException)
        this.UnhandledException += OnAppUnhandledException;

        // Unobserved task exceptions
        TaskScheduler.UnobservedTaskException += OnUnobservedTaskException;
    }

    /// <summary>
    /// Handles fatal AppDomain unhandled exceptions.
    /// </summary>
    private void OnAppDomainUnhandledException(object sender, System.UnhandledExceptionEventArgs e)
    {
        var ex = e.ExceptionObject as Exception;
        StartupLogger.Log("App", $"[FATAL] AppDomain unhandled exception: {ex?.Message}\n{ex?.StackTrace}");
        _logService?.LogError($"Fatal unhandled exception: {ex?.Message}", ex);
    }

    /// <summary>
    /// Handles WinUI 3 unhandled exceptions.
    /// </summary>
    private void OnAppUnhandledException(object sender, Microsoft.UI.Xaml.UnhandledExceptionEventArgs e)
    {
        StartupLogger.Log("App", $"[CRASH] Unhandled UI exception: {e.Exception?.Message}\n{e.Exception?.StackTrace}\nInner: {e.Exception?.InnerException?.Message}\n{e.Exception?.InnerException?.StackTrace}");
        _logService?.LogError($"Unhandled UI exception: {e.Exception?.Message}", e.Exception);
        e.Handled = true; // Prevent crash if possible
    }

    /// <summary>
    /// Handles unobserved task exceptions.
    /// </summary>
    private void OnUnobservedTaskException(object? sender, UnobservedTaskExceptionEventArgs e)
    {
        StartupLogger.Log("App", $"[ERROR] Unobserved task exception: {e.Exception?.Message}\n{e.Exception?.StackTrace}");
        _logService?.LogError($"Unobserved task exception: {e.Exception?.Message}", e.Exception);
        e.SetObserved(); // Prevent crash
    }

    /// <summary>
    /// Invoked when the application is launched.
    /// </summary>
    /// <param name="args">Details about the launch request and process.</param>
    protected override async void OnLaunched(Microsoft.UI.Xaml.LaunchActivatedEventArgs args)
    {
        StartupLogger.Log("App", "OnLaunched starting");
        try
        {
            // Build the host with DI container using CompositionRoot
            StartupLogger.Log("App", "Building DI host...");
            var hostTimer = System.Diagnostics.Stopwatch.StartNew();
            _host = CompositionRoot.CreateWinhanceHost().Build();
            StartupLogger.Log("App", $"DI host built in {hostTimer.ElapsedMilliseconds} ms");

            // Initialize log service for exception handlers and file logging
            try
            {
                _logService = Services.GetService<ILogService>();
                StartupLogger.Log("App", "LogService obtained");

                // Start file logging to C:\ProgramData\Winhance\Logs
                try
                {
                    // Wire up interactive user service and system info provider for logging
                    var interactiveUserService = Services.GetService<IInteractiveUserService>();
                    if (_logService is Winhance.Core.Features.Common.Services.LogService concreteLogService)
                    {
                        if (interactiveUserService != null)
                        {
                            concreteLogService.SetInteractiveUserService(interactiveUserService);
                        }

                    }
                    if (_logService is Winhance.Core.Features.Common.Services.LogService fastLog)
                        fastLog.StartLogWithoutDiagnostics();
                    else _logService?.StartLog();
                    StartupLogger.Log("App", "LogService.StartLog() called - file logging initialized");
                    var logPath = _logService?.GetLogPath();
                    StartupLogger.Log("App", $"Log file path: {logPath}");
                    _logService?.LogInformation("Winhance application starting...");
                }
                catch (Exception startLogEx)
                {
                    StartupLogger.Log("App", $"StartLog() FAILED: {startLogEx.Message}");
                    StartupLogger.Log("App", $"StartLog() Stack: {startLogEx.StackTrace}");
                }
            }
            catch (Exception ex)
            {
                StartupLogger.Log("App", $"LogService unavailable: {ex.Message}");
            }

            // Initialize localization before creating any UI
            StartupLogger.Log("App", "Initializing localization...");
            InitializeLocalization();
            StartupLogger.Log("App", "Localization initialized");

            var background = Environment.GetCommandLineArgs().Contains("--background", StringComparer.OrdinalIgnoreCase);
            var preferences = Services.GetRequiredService<IUserPreferencesService>();
            if (preferences.GetPreference("ResidentEnabled", false))
            {
                try { await Task.Run(Helpers.ResidentStartup.MigrateLegacyRegistration); }
                catch (Exception ex) { _logService?.LogWarning($"Startup entry migration failed: {ex.Message}"); }
            }
            // Complete restoration before exposing the tray/window, so a newer user choice cannot be overwritten.
            // Opening Winhance manually must not override a plan changed outside Winhance.
            string? startupPowerError = null;
            if (Environment.GetCommandLineArgs().Contains("--start-at-logon", StringComparer.OrdinalIgnoreCase))
            {
                var restored = await Task.Run(() => Services.GetRequiredService<ITrayPowerPlanService>().RestoreLastSelectionAsync());
                if (!restored.Success) _logService?.LogWarning($"Startup power plan restoration failed: {restored.ErrorMessage}");
                StartupLogger.Log("App", restored.Success ? "Logon power plan restoration completed or not configured" : $"Logon power plan restoration failed: {restored.ErrorMessage}");
            }
            if (!Program.ResumedResident)
            {
                var profileResult = await Task.Run(async () =>
                {
                    var native = Services.GetRequiredService<IPowerValueOperations>();
                    if (native.GetActiveScheme(out var active) != 0)
                        return new Winhance.Core.Features.Common.Models.PowerProfileResult(false, false, 0, "Cannot read active power plan.");
                    return await Services.GetRequiredService<IPowerProfileService>().ApplySavedAsync(active.ToString());
                });
                if (!profileResult.Success)
                {
                    _logService?.LogWarning($"Saved startup power values failed: {profileResult.Error}");
                    startupPowerError = Services.GetRequiredService<ILocalizationService>().GetString(profileResult.Saved ? "PowerSave_SavedNotApplied" : "PowerSave_Failed", profileResult.Error ?? "");
                }
            }
            try { SetResident(background || Program.ResumedResident || preferences.GetPreference("ResidentEnabled", false) || preferences.GetPreference("TrayIconEnabled", false)); }
            catch (Exception trayError)
            {
                _logService?.LogWarning($"Notification icon unavailable: {trayError.Message}");
                background = false;
                IsResident = false;
            }
            if (startupPowerError != null) _tray?.ShowError(startupPowerError);
            var refreshDispatcher = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
            _displayRefreshMonitor = new Helpers.DisplayRefreshMonitor(
                Services.GetRequiredService<IDisplayRefreshService>(), Services.GetRequiredService<Winhance.Core.Features.Common.Events.IEventBus>(),
                Services.GetRequiredService<ILogService>(), error => refreshDispatcher.TryEnqueue(() =>
                    _tray?.ShowError(Services.GetRequiredService<ILocalizationService>().GetString("DisplayRefresh_Failed", error))),
                () => Services.GetRequiredService<IPowerValueOperations>().GetActiveScheme(out var active) == 0 ? active.ToString() : null);
            try
            {
                var resumeDisplay = Environment.GetCommandLineArgs().Contains("--resume-display", StringComparer.OrdinalIgnoreCase);
                _displayRefreshMonitor.Start(verifyAtStartup: !Program.ResumedResident || resumeDisplay);
            }
            catch (Exception ex) { _displayRefreshMonitor.Dispose(); _displayRefreshMonitor = null; _logService?.LogWarning($"Display refresh notifications failed: {ex.Message}"); }
            if (Services.GetRequiredService<IApplicationCloseService>() is Features.Common.Services.ApplicationCloseService close)
                close.ShutdownAction = () => { _displayRefreshMonitor?.Dispose(); _tray?.Dispose(); Exit(); };
            _launchReady = true;
            if (!background || _windowRequested) ShowMainWindow();
            StartupLogger.Log("App", background ? "Resident started without creating MainWindow" : "Main window startup initiated");
        }
        catch (Exception ex)
        {
            StartupLogger.Log("App", $"OnLaunched EXCEPTION: {ex}");
            throw;
        }
    }

    /// <summary>
    /// Initializes the localization system for use with x:Bind in XAML.
    /// </summary>
    private void InitializeLocalization()
    {
        try
        {
            var localizationService = Services.GetRequiredService<ILocalizationService>();

            // Load and apply the saved language preference (sync to avoid async deadlock on UI thread)
            var preferencesService = Services.GetRequiredService<IUserPreferencesService>();
            var savedLanguage = preferencesService.GetPreference("Language", "en");
            localizationService.SetLanguage(savedLanguage);
        }
        catch (Exception ex)
        {
            // Log error but don't crash - app will show key names
            _logService?.LogDebug($"Failed to initialize localization: {ex.Message}");
        }
    }

    /// <summary>
    /// Initializes the theme system and loads the saved user preference.
    /// </summary>
    private void InitializeTheme()
    {
        try
        {
            var themeService = Services.GetRequiredService<IThemeService>();
            themeService.LoadSavedTheme();
        }
        catch (Exception ex)
        {
            // Log error but don't crash - app will use default theme
            _logService?.LogDebug($"Failed to load theme: {ex.Message}");
        }
    }

}
