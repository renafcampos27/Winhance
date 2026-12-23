using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Common.Enums;
using Winhance.Infrastructure.Features.Common.Services;
using Microsoft.UI.Xaml.Navigation;
using Winhance.UI.Features.Optimize.ViewModels;

namespace Winhance.UI.Features.Optimize.Pages;

/// <summary>
/// Detail page for Power optimization settings.
/// </summary>
public sealed partial class PowerOptimizePage : Page
{
    public OptimizeViewModel ViewModel { get; }
    private bool _loadingPreferences = true;
    private bool _saving;
    private readonly Helpers.PowerEditQueue _edits;
    private Task? _automaticSave;
    private readonly List<SettingItemViewModel> _observedRows = new();
    private void ObserveEdits()
    {
        foreach (var row in _observedRows) { row.PowerValueEdited -= PowerValueEdited; row.BeforePowerPlanChange = null; }
        _observedRows.Clear();
        foreach (var row in ViewModel.PowerViewModel.Settings)
        {
            row.PowerValueEdited += PowerValueEdited;
            if (row.IsPowerPlanSetting) row.BeforePowerPlanChange = App.FlushPowerSavesAsync;
            _observedRows.Add(row);
        }
    }
    private void PowerValueEdited(object? sender, EventArgs e)
    {
        if (App.Services.GetRequiredService<IApplicationModeService>().CurrentMode != WinhanceMode.Normal) return;
        var save = _edits.Enqueue(sender is SettingItemViewModel { InputType: InputType.NumericRange });
        if (_automaticSave != save)
        {
            _automaticSave = save;
            App.TrackPowerSave(_automaticSave);
        }
    }
    private async Task SaveAutomaticallyAsync()
    {
        while (_saving || App.Services.GetRequiredService<ITaskProgressService>().IsTaskRunning || ViewModel.PowerViewModel.IsLoading)
            await Task.Delay(50);
        if (ViewModel.PowerViewModel.Settings.Any(row => row.HasUnsavedPowerValues))
            await SavePowerValuesAsync(true);
    }
    private void FlushEdits() => _ = _edits.Flush();
    private void CommitFocusedEdit()
    {
        // A tray click or window close can leave the NumberBox text editor
        // focused. Let WinUI validate and commit it before draining the queue.
        if (XamlRoot != null && Microsoft.UI.Xaml.Input.FocusManager.GetFocusedElement(XamlRoot) is DependencyObject focused)
        {
            for (var parent = focused; parent != null && parent != this; parent = Microsoft.UI.Xaml.Media.VisualTreeHelper.GetParent(parent))
            {
                if (parent is not NumberBox) continue;
                SavePowerValuesButton.Focus(FocusState.Programmatic);
                break;
            }
        }
        FlushEdits();
    }
    private ILocalizationService Localization => App.Services.GetRequiredService<ILocalizationService>();

    public PowerOptimizePage()
    {
        _edits = new(SaveAutomaticallyAsync);
        this.InitializeComponent();
        ViewModel = App.Services.GetRequiredService<OptimizeViewModel>();
        PowerValuesList.UseVirtualizedList();
        PowerValuesList.LostFocus += (_, _) => FlushEdits();
        DisplayRefreshExpander.Header = Localization.GetString("DisplayRefresh_Title");
        DisplayRefreshDescription.Text = Localization.GetString("DisplayRefresh_Description");
        DisplayRefreshPlanPicker.Header = Localization.GetString("DisplayRefresh_Plan");
        ToolTipService.SetToolTip(RefreshDisplaysButton, Localization.GetString("DisplayRefresh_Reload"));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(RefreshDisplaysButton, Localization.GetString("DisplayRefresh_Reload"));
        DisplayRefreshExpander.Expanding += async (_, _) => { if (!_refreshSaving) await ReloadDisplayRefreshAsync(); };
        SavePowerValuesButton.Content = Localization.GetString("PowerSave_Button");
        PowerSaveDescription.Text = Localization.GetString("PowerSave_Description");
        AutoApplyPowerValuesToggle.Header = Localization.GetString("PowerSave_AutoApply");
        AutoApplyPowerValuesToggle.IsOn = App.Services.GetRequiredService<IUserPreferencesService>()
            .GetPreference(PowerProfileService.AutoApplyKey, true);
        _loadingPreferences = false;
        Loaded += (_, _) =>
        {
            App.PowerFlushRequested += CommitFocusedEdit;
            ObserveEdits();
            ViewModel.PropertyChanged += SettingsChanged;
            if (ViewModel.PowerViewModel is PowerOptimizationsViewModel power) power.PropertyChanged += SettingsChanged;
        };
        Unloaded += (_, _) =>
        {
            App.PowerFlushRequested -= CommitFocusedEdit;
            FlushEdits();
            ViewModel.PropertyChanged -= SettingsChanged;
            if (ViewModel.PowerViewModel is PowerOptimizationsViewModel power) power.PropertyChanged -= SettingsChanged;
            foreach (var row in _observedRows) { row.PowerValueEdited -= PowerValueEdited; row.BeforePowerPlanChange = null; }
            _observedRows.Clear();
        };
    }
    private void SettingsChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    { if (e.PropertyName == "Settings") ObserveEdits(); }

    private void ShowSaveStatus(string message, InfoBarSeverity severity)
    {
        PowerSaveStatus.Message = message;
        PowerSaveStatus.Severity = severity;
        PowerSaveStatus.IsOpen = true;
    }

    private async void AutoApplyPowerValues_Toggled(object sender, RoutedEventArgs e)
    {
        if (_loadingPreferences) return;
        AutoApplyPowerValuesToggle.IsEnabled = false;
        var preferences = App.Services.GetRequiredService<IUserPreferencesService>();
        var previous = preferences.GetPreference(PowerProfileService.AutoApplyKey, true);
        try
        {
            var result = await preferences.SetPreferenceAsync(PowerProfileService.AutoApplyKey, AutoApplyPowerValuesToggle.IsOn);
            if (!result.Success) throw new InvalidOperationException(result.ErrorMessage);
        }
        catch (Exception ex)
        {
            _loadingPreferences = true; AutoApplyPowerValuesToggle.IsOn = previous; _loadingPreferences = false;
            ShowSaveStatus(ex.Message, InfoBarSeverity.Error);
        }
        finally { AutoApplyPowerValuesToggle.IsEnabled = true; }
    }

    private async void SavePowerValues_Click(object sender, RoutedEventArgs e)
    {
        var save = SavePowerValuesAsync(false);
        App.TrackPowerSave(save);
        await save;
    }
    private async Task SavePowerValuesAsync(bool automatic)
    {
        if (_saving) return;
        var progress = App.Services.GetRequiredService<ITaskProgressService>();
        var rows = ViewModel.PowerViewModel.Settings;
        if (progress.IsTaskRunning || ViewModel.PowerViewModel.IsLoading)
        {
            ShowSaveStatus(Localization.GetString("PowerSave_Busy"), InfoBarSeverity.Warning);
            return;
        }
        if (App.Services.GetRequiredService<IApplicationModeService>().CurrentMode != WinhanceMode.Normal)
        {
            ShowSaveStatus(Localization.GetString("PowerSave_Review"), InfoBarSeverity.Warning);
            return;
        }
        // Capture the displayed plan before awaiting edits; validate it again at the native boundary.
        var planRow = rows.FirstOrDefault(row => row.IsPowerPlanSetting);
        var plan = planRow?.ComboBoxOptions.FirstOrDefault(option => Equals(option.Value, planRow.SelectedValue))?.Tag as PowerPlanComboBoxOption;
        if (plan?.SystemPlan == null)
        {
            ShowSaveStatus(Localization.GetString("PowerSave_ReloadPlan"), InfoBarSeverity.Error);
            return;
        }
        bool started = false;
        _saving = true;
        if (!automatic) SavePowerValuesButton.IsEnabled = PowerValuesList.IsEnabled = AutoApplyPowerValuesToggle.IsEnabled = false;
        try
        {
            if (!automatic)
            {
                progress.StartTask(Localization.GetString("PowerSave_Button"), true); started = true;
                progress.UpdateDetailedProgress(new TaskProgressDetail { Progress = 0, StatusText = "A preparar os valores editados...",
                    TerminalOutput = "A preparar os valores editados...", IsIndeterminate = false });
            }
            var deadline = DateTime.UtcNow.AddSeconds(10);
            while (rows.Any(row => row.IsApplying) || ViewModel.PowerViewModel is PowerOptimizationsViewModel { IsRefreshingPowerValues: true })
            {
                if (DateTime.UtcNow >= deadline) throw new InvalidOperationException(Localization.GetString("PowerSave_Busy"));
                await Task.Delay(25);
            }
            var edits = rows.Where(row => row.SettingDefinition?.PowerCfgSettings?.Count > 0 && !row.IsLocked)
                .Select(row =>
                {
                    int? single = row.InputType switch
                    {
                        InputType.NumericRange => row.NumericValue,
                        InputType.Selection => row.SelectedValue is int selection ? selection : null,
                        InputType.Toggle => row.IsSelected ? 1 : 0,
                        _ => null
                    };
                    int? ac = row.SupportsSeparateACDC ? row.InputType == InputType.NumericRange ? row.AcNumericValue : row.AcValue : single;
                    int? dc = row.SupportsSeparateACDC ? row.InputType == InputType.NumericRange ? row.DcNumericValue : row.DcValue : single;
                    return new PowerProfileEdit(row.SettingId, row.Name, ac, dc);
                }).ToArray();
            var versions = rows.ToDictionary(row => row, row => row.PowerEditVersion);
            var result = await Task.Run(() => App.Services.GetRequiredService<IPowerProfileService>()
                .SaveAndApplyAsync(plan.SystemPlan.Guid, edits));
            if (result.Success)
            {
                ShowSaveStatus(Localization.GetString("PowerSave_Verified", result.VerifiedCount), InfoBarSeverity.Success);
                foreach (var row in rows) row.AcceptSavedPowerValues(versions[row]);
                // SaveAndApply already re-read every native value; avoid a second full discovery here.
            }
            else
                ShowSaveStatus(Localization.GetString(result.Saved ? "PowerSave_SavedNotApplied" : "PowerSave_Failed", result.Error ?? ""), InfoBarSeverity.Error);
        }
        catch (Exception ex) { ShowSaveStatus(ex.Message, InfoBarSeverity.Error); }
        finally
        {
            if (started) progress.CompleteTask();
            _saving = false;
            if (!automatic) SavePowerValuesButton.IsEnabled = PowerValuesList.IsEnabled = AutoApplyPowerValuesToggle.IsEnabled = true;
        }
    }

    protected override void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);

        // Apply search filter if passed as parameter
        if (e.Parameter is string searchText && !string.IsNullOrWhiteSpace(searchText))
        {
            ViewModel.SearchText = searchText;
        }

        // Lightweight refresh: re-read setting states from the system
        if (ViewModel.PowerViewModel is PowerOptimizationsViewModel power)
            _ = power.RefreshOnNavigationAsync();
        else
            _ = ViewModel.PowerViewModel.RefreshSettingStatesAsync();
    }
}
