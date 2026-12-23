using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.Optimize.Models;

namespace Winhance.UI.Features.Optimize.Pages;

public sealed partial class PowerOptimizePage
{
    private bool _refreshLoading, _refreshRendering, _refreshSaving;
    private IReadOnlyList<DisplayRefreshInfo> _refreshMonitors = Array.Empty<DisplayRefreshInfo>();
    private string? _selectedDisplayPlan;
    private readonly Dictionary<string, Action<int, bool>> _updateRate = new(StringComparer.OrdinalIgnoreCase);

    private void UpdateDisplayRefreshEnabled()
    {
        var enabled = !_refreshLoading && !_refreshRendering && !_refreshSaving;
        RefreshDisplaysButton.IsEnabled = DisplayRefreshPlanPicker.IsEnabled = DisplayRefreshEditor.IsEnabled = enabled;
    }
    private async void RefreshDisplays_Click(object sender, RoutedEventArgs e) => await ReloadDisplayRefreshAsync(force: true);
    private async void DisplayRefreshPlan_SelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_refreshLoading || _refreshRendering || _refreshSaving || DisplayRefreshPlanPicker.SelectedItem is not ComboBoxItem { Tag: PowerPlan plan }) return;
        _selectedDisplayPlan = plan.Guid;
        DisplayRefreshStatus.IsOpen = false;
        await RenderDisplayRefreshPlanAsync(); // Browsing another plan does not activate it or write preferences.
    }
    private async Task ReloadDisplayRefreshAsync(bool force = false)
    {
        if (_refreshLoading) return;
        _refreshLoading = true;
        UpdateDisplayRefreshEnabled();
        try
        {
            var query = App.Services.GetRequiredService<IPowerSettingsQueryService>();
            var screens = App.Services.GetRequiredService<IDisplayRefreshService>().GetDisplaysAsync();
            var inventory = Task.Run(() =>
            {
                if (force) query.InvalidateCache();
                return query.GetAvailablePowerPlansAsync();
            });
            await Task.WhenAll(screens, inventory);
            _refreshMonitors = await screens;
            var available = await inventory;
            var plans = available.GroupBy(p => p.Guid, StringComparer.OrdinalIgnoreCase).Select(g => g.First()).OrderBy(p => p.Name).ToArray();
            var selected = plans.FirstOrDefault(p => string.Equals(p.Guid, _selectedDisplayPlan, StringComparison.OrdinalIgnoreCase))
                ?? plans.FirstOrDefault(p => p.IsActive) ?? plans.FirstOrDefault();
            DisplayRefreshPlanPicker.Items.Clear();
            foreach (var plan in plans)
            {
                var item = new ComboBoxItem { Content = plan.IsActive ? Localization.GetString("DisplayRefresh_ActivePlan", plan.Name) : plan.Name, Tag = plan };
                DisplayRefreshPlanPicker.Items.Add(item);
                if (plan == selected) DisplayRefreshPlanPicker.SelectedItem = item;
            }
            _selectedDisplayPlan = selected?.Guid;
            await RenderDisplayRefreshPlanAsync();
        }
        catch (Exception ex) { ShowDisplayRefreshStatus(Localization.GetString("DisplayRefresh_Failed", ex.Message), InfoBarSeverity.Error); }
        finally { _refreshLoading = false; UpdateDisplayRefreshEnabled(); }
    }
    private async Task RenderDisplayRefreshPlanAsync()
    {
        if (_refreshRendering) return;
        _refreshRendering = true;
        UpdateDisplayRefreshEnabled();
        try
        {
            if (DisplayRefreshPlanPicker.SelectedItem is not ComboBoxItem { Tag: PowerPlan plan })
            {
                DisplayRefreshRows.Children.Clear();
                _updateRate.Clear();
                DisplayRefreshPlanHint.Text = Localization.GetString("DisplayRefresh_NoPlans");
                return;
            }
            DisplayRefreshPlanHint.Text = Localization.GetString(plan.IsActive ? "DisplayRefresh_ActiveHint" : "DisplayRefresh_InactiveHint");
            var service = App.Services.GetRequiredService<IDisplayRefreshService>();
            var stored = await Task.Run(() => service.GetProfileAsync(plan.Guid, _refreshMonitors));
            _updateRate.Clear();
            DisplayRefreshRows.Children.Clear();
            var monitors = _refreshMonitors.Concat(stored.Where(p => !_refreshMonitors.Any(m => string.Equals(m.MonitorId, p.MonitorId, StringComparison.OrdinalIgnoreCase)))
                .Select(p => new DisplayRefreshInfo(p.MonitorId, Localization.GetString("DisplayRefresh_Disconnected"), 0, 0, 0, Array.Empty<int>()))).ToArray();
            if (monitors.Length == 0)
                DisplayRefreshRows.Children.Add(new TextBlock { Text = Localization.GetString("DisplayRefresh_Empty"), TextWrapping = TextWrapping.Wrap });
            foreach (var monitor in monitors)
            {
                var saved = stored.FirstOrDefault(p => string.Equals(p.MonitorId, monitor.MonitorId, StringComparison.OrdinalIgnoreCase));
                int? selectedHz = saved?.Hertz;
                TextBlock? current = null;
                var body = new StackPanel { Spacing = 8 };
                body.Children.Add(new TextBlock { Text = monitor.Name, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap });
                if (monitor.Width > 0)
                    body.Children.Add(current = new TextBlock { Text = Localization.GetString("DisplayRefresh_Current", monitor.CurrentHz, monitor.Width, monitor.Height), FontSize = 12, Opacity = 0.8, TextWrapping = TextWrapping.Wrap });
                if (monitor.Width > 0 && !monitor.SupportedHz.Any(hz => hz is 59 or 60))
                {
                    body.Children.Add(new TextBlock { Text = Localization.GetString("DisplayRefresh_No60Hz"), TextWrapping = TextWrapping.Wrap });
                    var advancedDisplay = new Button { Content = Localization.GetString("DisplayRefresh_OpenAdvanced") };
                    advancedDisplay.Click += async (_, _) => await Windows.System.Launcher.LaunchUriAsync(new Uri("ms-settings:display-advanced"));
                    body.Children.Add(advancedDisplay);
                }
                var choices = monitor.SupportedHz.Distinct().Order().Select(hz => new RefreshChoice(hz, $"{hz} Hz")).ToList();
                if (saved != null && !monitor.SupportedHz.Contains(saved.Hertz))
                    choices.Add(new(saved.Hertz, Localization.GetString("DisplayRefresh_Unavailable", saved.Hertz), false));
                // A small set is visible at a glance. Larger lists retain a compact drop-down.
                bool ready = false;
                Control selector;
                if (choices.Count <= 5)
                {
                    var buttons = new RadioButtons { MaxColumns = Math.Max(1, Math.Min(3, choices.Count)),
                        Header = Localization.GetString(saved == null ? "DisplayRefresh_Select" : "DisplayRefresh_Choose") };
                    foreach (var choice in choices)
                    {
                        var option = new RadioButton { Content = choice.Label, Tag = choice, IsEnabled = choice.Available };
                        buttons.Items.Add(option);
                        if (choice.Hertz == saved?.Hertz) buttons.SelectedItem = option;
                    }
                    buttons.SelectionChanged += async (_, _) =>
                    {
                        if (ready && buttons.SelectedItem is RadioButton { Tag: RefreshChoice choice })
                            await ChooseDisplayRefreshAsync(plan.Guid, monitor.MonitorId, choice, selectedHz);
                    };
                    selector = buttons;
                }
                else
                {
                    var picker = new ComboBox { Header = Localization.GetString("DisplayRefresh_Choose"),
                        PlaceholderText = Localization.GetString("DisplayRefresh_Select"), HorizontalAlignment = HorizontalAlignment.Stretch };
                    foreach (var choice in choices)
                    {
                        var option = new ComboBoxItem { Content = choice.Label, Tag = choice, IsEnabled = choice.Available };
                        picker.Items.Add(option);
                        if (choice.Hertz == saved?.Hertz) picker.SelectedItem = option;
                    }
                    picker.SelectionChanged += async (_, _) =>
                    {
                        if (ready && picker.SelectedItem is ComboBoxItem { Tag: RefreshChoice choice })
                            await ChooseDisplayRefreshAsync(plan.Guid, monitor.MonitorId, choice, selectedHz);
                    };
                    selector = picker;
                }
                if (choices.All(c => c.Available))
                    _updateRate[monitor.MonitorId] = (hz, active) =>
                    {
                        selectedHz = hz;
                        if (selector is RadioButtons radio) radio.Header = Localization.GetString("DisplayRefresh_Choose");
                        if (active && current != null)
                            current.Text = Localization.GetString("DisplayRefresh_Current", hz, monitor.Width, monitor.Height);
                    };
                // Realization/initial selection events must never erase a saved or unavailable rate.
                selector.Loaded += (_, _) => DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () => ready = true);
                body.Children.Add(selector);
                DisplayRefreshRows.Children.Add(new Border { Style = (Style)Resources["DisplayRefreshCardStyle"], Child = body });
            }
        }
        catch (Exception ex) { ShowDisplayRefreshStatus(Localization.GetString("DisplayRefresh_Failed", ex.Message), InfoBarSeverity.Error); }
        finally { _refreshRendering = false; UpdateDisplayRefreshEnabled(); }
    }
    private async Task ChooseDisplayRefreshAsync(string scheme, string monitorId, RefreshChoice choice, int? savedHz)
    {
        if (_refreshLoading || _refreshRendering || _refreshSaving || !choice.Available || choice.Hertz == savedHz) return;
        var save = SaveDisplayRefreshAsync(scheme, monitorId, choice.Hertz);
        App.TrackPowerSave(save);
        await save;
    }
    private async Task SaveDisplayRefreshAsync(string scheme, string monitorId, int hertz)
    {
        _refreshSaving = true;
        UpdateDisplayRefreshEnabled();
        try
        {
            if (App.Services.GetRequiredService<IApplicationModeService>().CurrentMode != WinhanceMode.Normal)
                throw new InvalidOperationException(Localization.GetString("PowerSave_Review"));
            ShowDisplayRefreshStatus(Localization.GetString("DisplayRefresh_Saving"), InfoBarSeverity.Informational);
            var result = await Task.Run(() => App.Services.GetRequiredService<IDisplayRefreshService>().SaveAsync(scheme, monitorId, hertz));
            App.Services.GetRequiredService<Winhance.Core.Features.Common.Events.IEventBus>()
                .Publish(new Winhance.Core.Features.Common.Events.DisplayRefreshProfileSavedEvent(scheme, result));
            if (result.Success && !result.Pending)
            {
                // A verified save already read the current mode. An inactive plan only
                // changed its preference, so keep the visible hardware state intact.
                if (result.AppliedCount > 0)
                    _refreshMonitors = _refreshMonitors.Select(m =>
                        string.Equals(m.MonitorId, monitorId, StringComparison.OrdinalIgnoreCase)
                            ? m with { CurrentHz = hertz } : m).ToArray();
                if (_updateRate.TryGetValue(monitorId, out var update)) update(hertz, result.AppliedCount > 0);
                else await RenderDisplayRefreshPlanAsync();
            }
            else
                await ReloadDisplayRefreshAsync();
            var key = !result.Success ? result.Saved ? "DisplayRefresh_SavedNotApplied" : "DisplayRefresh_Failed"
                : result.AppliedCount > 0 && !result.Pending ? "DisplayRefresh_Verified" : "DisplayRefresh_Saved";
            ShowDisplayRefreshStatus(Localization.GetString(key, result.Error ?? ""), result.Success ? InfoBarSeverity.Success : InfoBarSeverity.Error);
        }
        catch (Exception ex)
        {
            await ReloadDisplayRefreshAsync();
            ShowDisplayRefreshStatus(Localization.GetString("DisplayRefresh_Failed", ex.Message), InfoBarSeverity.Error);
        }
        finally { _refreshSaving = false; UpdateDisplayRefreshEnabled(); }
    }
    private sealed record RefreshChoice(int Hertz, string Label, bool Available = true);
    private void ShowDisplayRefreshStatus(string message, InfoBarSeverity severity)
    { DisplayRefreshStatus.Message = message; DisplayRefreshStatus.Severity = severity; DisplayRefreshStatus.IsOpen = true; }
}
