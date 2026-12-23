using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Navigation;
using Winhance.UI.Features.Settings.ViewModels;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;
using Winhance.UI.Helpers;

namespace Winhance.UI.Features.Settings;

/// <summary>
/// Settings page for application configuration.
/// </summary>
public sealed partial class SettingsPage : Page
{
    /// <summary>
    /// Gets the ViewModel for this page.
    /// </summary>
    public SettingsViewModel ViewModel { get; }
    private bool _loadingTrayPreferences = true;
    private bool _loadingPlans;
    private ILocalizationService Localization => App.Services.GetRequiredService<ILocalizationService>();
    private IUserPreferencesService Preferences => App.Services.GetRequiredService<IUserPreferencesService>();
    private ITrayPowerPlanService TrayPlans => App.Services.GetRequiredService<ITrayPowerPlanService>();
    private ComboBox[] PlanSelectors => new[] { TrayPlan1, TrayPlan2, TrayPlan3 };

    /// <summary>
    /// Creates a new instance of the SettingsPage.
    /// </summary>
    public SettingsPage()
    {
        // Resolve ViewModel from DI container
        ViewModel = App.Services.GetRequiredService<SettingsViewModel>();

        this.InitializeComponent();
        var localization = App.Services.GetRequiredService<Winhance.Core.Features.Common.Interfaces.ILocalizationService>();
        ResidentCard.Header = localization.GetString("Resident_Title");
        ResidentCard.Description = localization.GetString("Resident_Description");
        EnableResidentButton.Content = localization.GetString("Resident_Enable");
        DisableResidentButton.Content = localization.GetString("Resident_Disable");
        OpenStartupSettingsButton.Content = localization.GetString("Resident_OpenStartupSettings");
        RestorePowerPlanCard.Header = localization.GetString("TrayPower_RestoreTitle");
        RestorePowerPlanCard.Description = localization.GetString("TrayPower_RestoreDescription");
        RestorePowerPlanToggle.IsOn = Preferences.GetPreference("RestorePowerPlanOnLogon", true);
        ResidentStatusText.Text = localization.GetString(Winhance.UI.Helpers.ResidentStartup.HasStartupEntry
            ? "Resident_Registered" : "Resident_NotRegistered");
        TrayIconCard.Header = localization.GetString("TrayPower_IconTitle");
        TrayIconCard.Description = localization.GetString("TrayPower_IconDescription");
        TrayPlansCard.Header = localization.GetString("TrayPower_Title");
        TrayPlansCard.Description = localization.GetString("TrayPower_Description");
        SaveTrayPlansButton.Content = localization.GetString("TrayPower_Save");
        ReloadTrayPlansButton.Content = localization.GetString("TrayPower_Reload");
        InstallHighPerformanceButton.Content = localization.GetString("TrayPower_InstallHighPerformance");
        for (var slot = 0; slot < PlanSelectors.Length; slot++)
            PlanSelectors[slot].Header = localization.GetString("TrayPower_Slot", slot + 1);
        RefreshTrayToggle();
        Loaded += async (_, _) => await LoadTrayPlansAsync();

        // Settings page is lightweight - no need for caching
        this.NavigationCacheMode = NavigationCacheMode.Disabled;
    }
    private async void EnableResident_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e) => await SetResidentAsync(true);
    private async void OpenStartupSettings_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e) =>
        await Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:startupapps"));

    private async void RestorePowerPlan_Toggled(object sender, Microsoft.UI.Xaml.RoutedEventArgs e)
    {
        if (_loadingTrayPreferences) return;
        var previous = Preferences.GetPreference("RestorePowerPlanOnLogon", true);
        RestorePowerPlanToggle.IsEnabled = false;
        try
        {
            var saved = await Preferences.SetPreferenceAsync("RestorePowerPlanOnLogon", RestorePowerPlanToggle.IsOn);
            if (!saved.Success) throw new InvalidOperationException(saved.ErrorMessage);
        }
        catch (Exception ex)
        {
            _loadingTrayPreferences = true;
            RestorePowerPlanToggle.IsOn = previous;
            _loadingTrayPreferences = false;
            ResidentStatusText.Text = ex.Message;
        }
        finally { RestorePowerPlanToggle.IsEnabled = true; }
    }
    private async void DisableResident_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e) => await SetResidentAsync(false);
    private async Task SetResidentAsync(bool enabled)
    {
        EnableResidentButton.IsEnabled = DisableResidentButton.IsEnabled = false;
        try
        {
            if (App.Services.GetRequiredService<IInteractiveUserService>().IsOtsElevation)
                throw new ResidentStartupException("Resident_AccountRequired");

            await Task.Run(() => ResidentStartup.SetEnabled(enabled));
            var result = await Preferences.SetPreferenceAsync("ResidentEnabled", enabled);
            App.SetResident(enabled || Preferences.GetPreference("TrayIconEnabled", false));
            RefreshTrayToggle();
            if (!result.Success)
            {
                ResidentStatusText.Text = Localization.GetString("Resident_PreferenceError", result.ErrorMessage ?? "");
                return;
            }
            ResidentStatusText.Text = Localization.GetString(enabled ? "Resident_Enabled" : "Resident_Disabled");
        }
        catch (ResidentStartupException ex)
        {
            if (ex.InnerException is { } cause)
            {
                App.Services.GetService<ILogService>()?.LogWarning($"Automatic startup: {cause}");
                ResidentStatusText.Text = Localization.GetString(ex.LocalizationKey, $"0x{cause.HResult:X8}");
            }
            else
            {
                ResidentStatusText.Text = Localization.GetString(ex.LocalizationKey);
            }
        }
        catch (Exception ex) { ResidentStatusText.Text = ex.Message; }
        finally { EnableResidentButton.IsEnabled = DisableResidentButton.IsEnabled = true; }
    }

    private void RefreshTrayToggle()
    {
        _loadingTrayPreferences = true;
        var automatic = Preferences.GetPreference("ResidentEnabled", false);
        TrayIconToggle.IsOn = automatic || Preferences.GetPreference("TrayIconEnabled", false);
        // The automatic hidden launch must always retain an accessible icon.
        TrayIconToggle.IsEnabled = !automatic;
        _loadingTrayPreferences = false;
    }

    private async void TrayIcon_Toggled(object sender, Microsoft.UI.Xaml.RoutedEventArgs e)
    {
        if (_loadingTrayPreferences) return;
        var previous = Preferences.GetPreference("TrayIconEnabled", false);
        var requested = TrayIconToggle.IsOn;
        TrayIconToggle.IsEnabled = false;
        try
        {
            var saved = await Preferences.SetPreferenceAsync("TrayIconEnabled", requested);
            if (!saved.Success) throw new InvalidOperationException(saved.ErrorMessage);
            App.SetResident(requested || Preferences.GetPreference("ResidentEnabled", false));
            TrayPlansStatus.Text = Localization.GetString(requested ? "TrayPower_IconShown" : "TrayPower_IconHidden");
        }
        catch (Exception ex)
        {
            await Preferences.SetPreferenceAsync("TrayIconEnabled", previous);
            TrayPlansStatus.Text = ex.Message;
        }
        finally { RefreshTrayToggle(); }
    }

    private async void ReloadTrayPlans_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e) => await LoadTrayPlansAsync();
    private async Task LoadTrayPlansAsync()
    {
        if (_loadingPlans) return;
        _loadingPlans = true;
        SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = false;
        try
        {
            var installed = await Task.Run(() => TrayPlans.GetAvailablePlansAsync());
            InstallHighPerformanceButton.Visibility = installed.Count < 3 && !HasHighPerformancePlan(installed)
                ? Microsoft.UI.Xaml.Visibility.Visible : Microsoft.UI.Xaml.Visibility.Collapsed;
            var saved = await Preferences.GetPreferenceAsync("TrayPowerPlanGuids", Array.Empty<string>());
            var options = new[] { new PowerPlan { Name = Localization.GetString("TrayPower_Choose"), Guid = "" } }
                .Concat(installed).ToList();
            for (var slot = 0; slot < 3; slot++)
            {
                PlanSelectors[slot].ItemsSource = options;
                var guid = slot < saved.Length ? saved[slot] : "";
                PlanSelectors[slot].SelectedItem = options.FirstOrDefault(p => string.Equals(p.Guid, guid, StringComparison.OrdinalIgnoreCase)) ?? options[0];
            }
            TrayPlansStatus.Text = Localization.GetString(installed.Count < 3 ? "TrayPower_FewerPlans" : "TrayPower_Ready");
        }
        catch (Exception ex) { TrayPlansStatus.Text = ex.Message; }
        finally { _loadingPlans = false; SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = true; }
    }

    private static readonly PredefinedPowerPlan HighPerformance = PowerPlanDefinitions.BuiltInPowerPlans
        .Single(plan => plan.LocalizationKey == "PowerPlan_HighPerformance_Name");

    private bool HasHighPerformancePlan(IReadOnlyList<PowerPlan> plans)
    {
        var localName = Localization.GetString(HighPerformance.LocalizationKey);
        return plans.Any(plan => string.Equals(plan.Guid, HighPerformance.Guid, StringComparison.OrdinalIgnoreCase)
            || string.Equals(plan.Name, localName, StringComparison.OrdinalIgnoreCase)
            || string.Equals(plan.Name, HighPerformance.Name, StringComparison.OrdinalIgnoreCase)
            || string.Equals(plan.Name, "Elevado desempenho", StringComparison.OrdinalIgnoreCase));
    }

    private async void InstallHighPerformance_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e)
    {
        if (_loadingPlans || !InstallHighPerformanceButton.IsEnabled) return;
        InstallHighPerformanceButton.IsEnabled = SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = false;
        try
        {
            var installed = await Task.Run(() => TrayPlans.GetAvailablePlansAsync());
            if (!HasHighPerformancePlan(installed))
            {
                var schemes = App.Services.GetRequiredService<IPowerSchemeOperations>();
                var (code, created) = await Task.Run(() =>
                {
                    var result = schemes.DuplicateScheme(Guid.Parse(HighPerformance.Guid), out var guid);
                    return (result, guid);
                });
                if (code != 0 || created == Guid.Empty)
                {
                    TrayPlansStatus.Text = Localization.GetString("TrayPower_HighPerformanceFailed", code);
                    return;
                }
                installed = await Task.Run(() => TrayPlans.GetAvailablePlansAsync());
                if (!installed.Any(plan => Guid.TryParse(plan.Guid, out var guid) && guid == created))
                {
                    TrayPlansStatus.Text = Localization.GetString("TrayPower_HighPerformanceNotListed");
                    return;
                }
            }
            await LoadTrayPlansAsync();
        }
        catch (Exception ex) { TrayPlansStatus.Text = ex.Message; }
        finally { InstallHighPerformanceButton.IsEnabled = SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = true; }
    }

    private async void SaveTrayPlans_Click(object sender, Microsoft.UI.Xaml.RoutedEventArgs e)
    {
        SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = false;
        try
        {
            var selected = PlanSelectors.Select(c => (c.SelectedItem as PowerPlan)?.Guid ?? "").ToArray();
            var result = await Task.Run(() => TrayPlans.SaveShortcutsAsync(selected));
            TrayPlansStatus.Text = result.Success ? Localization.GetString("TrayPower_Saved") : result.ErrorMessage;
        }
        catch (Exception ex) { TrayPlansStatus.Text = ex.Message; }
        finally { SaveTrayPlansButton.IsEnabled = ReloadTrayPlansButton.IsEnabled = true; }
    }
}
