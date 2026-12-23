using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Winhance.Core.Features.Common.Extensions;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Common.Services;
using Winhance.UI.Features.Common.Controls;
using Winhance.UI.Features.SoftwareApps;
using Winhance.UI.Features.Optimize;
using Winhance.UI.Features.Customize;
using Winhance.UI.Features.Settings;
using Winhance.Core.Features.Common.Helpers;
using System;
using System.Threading;
using System.Threading.Tasks;

namespace Winhance.UI.Helpers;

/// <summary>
/// Manages the startup loading overlay and initial navigation sequence.
/// Extracted from MainWindow to reduce code-behind complexity.
/// </summary>
internal sealed class StartupUiCoordinator
{
    private readonly DispatcherQueue _dispatcherQueue;
    private readonly ILogService? _logService;

    /// <summary>
    /// Whether this is the first launch of the application.
    /// </summary>
    public bool IsFirstLaunch { get; private set; }

    public StartupUiCoordinator(DispatcherQueue dispatcherQueue, ILogService? logService)
    {
        _dispatcherQueue = dispatcherQueue;
        _logService = logService;
    }

    /// <summary>
    /// Sets all overlay text from localization keys and updates the loading logo.
    /// </summary>
    public void InitializeLoadingOverlay(
        TextBlock loadingTitleText,
        TextBlock loadingTaglineText,
        TextBlock loadingStatusText,
        Image loadingLogo,
        Grid rootGrid)
    {
        UpdateLoadingLogo(loadingLogo, rootGrid);

        try
        {
            var localizationService = App.Services.GetService<ILocalizationService>();
            if (localizationService != null)
            {
                loadingTitleText.Text = localizationService.GetString("App_Title");
                loadingTaglineText.Text = localizationService.GetString("App_Tagline");
                loadingStatusText.Text = localizationService.GetString("Loading_PreparingApp");
            }
        }
        catch (Exception ex)
        {
            App.Services.GetService<ILogService>()?.LogDebug($"Failed to set loading overlay text: {ex.Message}");
        }
    }

    /// <summary>
    /// Sets the loading overlay logo based on the current theme.
    /// </summary>
    public void UpdateLoadingLogo(Image loadingLogo, Grid rootGrid)
    {
        try
        {
            var isDark = rootGrid.ActualTheme != ElementTheme.Light;
            var logoUri = isDark
                ? "ms-appx:///Assets/AppIcons/winhance-rocket-white-transparent-bg.png"
                : "ms-appx:///Assets/AppIcons/winhance-rocket-black-transparent-bg.png";
            var bitmapImage = new BitmapImage();
            bitmapImage.DecodePixelWidth = 256;
            bitmapImage.DecodePixelHeight = 256;
            bitmapImage.DecodePixelType = DecodePixelType.Logical;
            bitmapImage.UriSource = new Uri(logoUri);
            loadingLogo.Source = bitmapImage;
        }
        catch (Exception ex)
        {
            _logService?.LogDebug($"Failed to set loading logo: {ex.Message}");
        }
    }

    /// <summary>
    /// Delegates startup to the orchestrator, then dispatches completion on the UI thread.
    /// </summary>
    public async Task RunStartupAndCompleteAsync(
        TextBlock loadingStatusText,
        Frame contentFrame,
        NavSidebar navSidebar,
        Grid loadingOverlay,
        Action markStartupComplete)
    {
        var prerequisitesTimer = System.Diagnostics.Stopwatch.StartNew();
        try
        {
            var orchestrator = App.Services.GetRequiredService<IStartupOrchestrator>();

            var statusProgress = new Progress<string>(localizationKey =>
            {
                _dispatcherQueue.TryEnqueue(() =>
                {
                    try
                    {
                        var localizationService = App.Services.GetService<ILocalizationService>();
                        loadingStatusText.Text = localizationService?.GetString(localizationKey) ?? localizationKey;
                    }
                    catch
                    {
                        loadingStatusText.Text = localizationKey;
                    }
                });
            });

            var detailedProgress = new Progress<TaskProgressDetail>(detail =>
            {
                if (!string.IsNullOrEmpty(detail.StatusText))
                {
                    _dispatcherQueue.TryEnqueue(() =>
                    {
                        try { loadingStatusText.Text = detail.StatusText; }
                        catch (Exception ex)
                        {
                            App.Services.GetService<ILogService>()?.LogDebug(
                                $"Failed to update loading status text: {ex.Message}");
                        }
                    });
                }
            });

            // Several native discovery calls complete synchronously before their first await.
            // Run this prerequisite work off the dispatcher while the window paints.
            var result = await Task.Run(() => orchestrator.RunStartupSequenceAsync(statusProgress, detailedProgress))
                .ConfigureAwait(false);
            IsFirstLaunch = result.IsFirstLaunch;
            StartupLogger.Log("StartupUiCoordinator", $"Prerequisites completed in {prerequisitesTimer.ElapsedMilliseconds} ms off the UI thread");
        }
        catch (Exception ex)
        {
            StartupLogger.Log("StartupUiCoordinator", $"RunStartupAndCompleteAsync EXCEPTION: {ex}");
        }

        // Always complete startup on the UI thread so the app is usable.
        // A bare DispatcherQueue.TryEnqueue callback runs on the UI thread but
        // installs no SynchronizationContext — so every `await` of background
        // work inside CompleteStartupAsync (SoftwareApps load, icon resolution)
        // would resume on a thread-pool thread and mutate bound UI off-thread,
        // leaving the Windows/External Apps lists stuck on "Loaded N items"
        // with stale install status. Install the dispatcher SynchronizationContext
        // so continuations marshal back to the UI thread for the whole chain.
        _dispatcherQueue.TryEnqueue(() =>
        {
            if (SynchronizationContext.Current is null)
            {
                SynchronizationContext.SetSynchronizationContext(
                    new DispatcherQueueSynchronizationContext(_dispatcherQueue));
            }

            _ = CompleteStartupAsync(contentFrame, navSidebar, loadingOverlay, markStartupComplete);
        });
    }

    /// <summary>
    /// Restores the last section; the software catalog is loaded only when that section is requested.
    /// </summary>
    private async Task CompleteStartupAsync(
        Frame contentFrame,
        NavSidebar navSidebar,
        Grid loadingOverlay,
        Action markStartupComplete)
    {
        StartupLogger.Log("StartupUiCoordinator", "CompleteStartupAsync starting");

        try
        {
            var preferences = App.Services.GetRequiredService<IUserPreferencesService>();
            var initialTag = StartupPageSelection.Resolve(preferences.GetPreference(StartupPageSelection.PreferenceKey, ""));
            navSidebar.SelectedTag = initialTag;
            var pageType = initialTag switch
            {
                "Optimize" => typeof(OptimizePage),
                "Customize" => typeof(CustomizePage),
                "SoftwareApps" => typeof(SoftwareAppsPage),
                _ => typeof(SettingsPage)
            };
            contentFrame.Navigate(pageType, initialTag == "SoftwareApps" ? "startup" : null);
            StartupLogger.Log("StartupUiCoordinator", $"Initial section: {initialTag}");

            // Each app list owns its loading state; unrelated sections do not start AppX/DISM/icon work.
            var page = contentFrame.Content as SoftwareAppsPage;
            if (page != null)
            {
                StartupLogger.Log("StartupUiCoordinator", "Starting Windows Apps initialization in background...");
                page.ViewModel.InitializeWindowsAppsAsync().FireAndForget(_logService!);


                StartupLogger.Log("StartupUiCoordinator", "Kicking off External Apps initialization in background");
                page.ViewModel.InitializeExternalAppsAsync().FireAndForget(_logService!);
            }
        }
        catch (Exception ex)
        {
            StartupLogger.Log("StartupUiCoordinator", $"Initial section failed: {ex.Message}");
            _logService?.LogWarning($"Initial section failed: {ex.Message}");
        }

        // Hide overlay and mark startup complete
        markStartupComplete();
        loadingOverlay.Visibility = Visibility.Collapsed;
        StartupLogger.Log("StartupUiCoordinator", "Startup complete, overlay hidden");
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering += InitialViewRendering;

        // Show first-launch restore point offer if this is the first launch
        try
        {
            if (IsFirstLaunch)
            {
                var startupNotifications = App.Services.GetRequiredService<IStartupNotificationService>();
                await startupNotifications.ShowFirstLaunchRestoreOfferAsync();
            }
        }
        catch (Exception ex)
        {
            StartupLogger.Log("StartupUiCoordinator", $"Startup notification failed: {ex.Message}");
        }

    }

    private void InitialViewRendering(object? sender, object args)
    {
        Microsoft.UI.Xaml.Media.CompositionTarget.Rendering -= InitialViewRendering;
        var elapsed = DateTime.Now;
        _dispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () =>
        {
            Task.Run(() =>
            {
                StartupLogger.Log("StartupUiCoordinator", $"Initial view rendering at {elapsed:HH:mm:ss.fff}");
                if (_logService is not LogService log) return;
                var provider = App.Services.GetService<ISystemInfoProvider>();
                if (provider != null) log.SetSystemInfoProvider(provider);
                log.WriteSystemDiagnostics();
            }).FireAndForget(_logService!);
        });
    }
}
