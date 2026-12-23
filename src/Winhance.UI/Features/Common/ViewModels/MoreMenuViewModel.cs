using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Interfaces;

namespace Winhance.UI.Features.Common.ViewModels;

/// <summary>
/// ViewModel for the More menu flyout, providing localized strings and commands.
/// </summary>
public partial class MoreMenuViewModel : ObservableObject, IDisposable
{
    private bool _disposed;
    private readonly ILocalizationService _localizationService;
    private readonly IVersionService _versionService;
    private readonly ILogService _logService;
    private readonly IApplicationCloseService _applicationCloseService;
    private readonly IFileSystemService _fileSystemService;
    private readonly IExplorerWindowManager _explorerWindowManager;
    private readonly IChangeHistoryService _changeHistoryService;
    private readonly IProcessExecutor _processExecutor;

    [ObservableProperty]
    public partial string VersionInfo { get; set; }

    public MoreMenuViewModel(
        ILocalizationService localizationService,
        IVersionService versionService,
        ILogService logService,
        IApplicationCloseService applicationCloseService,
        IFileSystemService fileSystemService,
        IExplorerWindowManager explorerWindowManager,
        IChangeHistoryService changeHistoryService,
        IProcessExecutor processExecutor)
    {
        _localizationService = localizationService;
        _versionService = versionService;
        _logService = logService;
        _applicationCloseService = applicationCloseService;
        _fileSystemService = fileSystemService;
        _explorerWindowManager = explorerWindowManager;
        _changeHistoryService = changeHistoryService;
        _processExecutor = processExecutor;
        VersionInfo = "Winhance";

        // Subscribe to language changes
        _localizationService.LanguageChanged += OnLanguageChanged;

        InitializeVersionInfo();
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _localizationService.LanguageChanged -= OnLanguageChanged;
    }

    /// <summary>
    /// Handles language changes to update localized strings.
    /// </summary>
    private void OnLanguageChanged(object? sender, EventArgs e)
    {
        OnPropertyChanged(nameof(MenuReleases));
        OnPropertyChanged(nameof(MenuWinhanceLogs));
        OnPropertyChanged(nameof(MenuChangeHistory));
        OnPropertyChanged(nameof(MenuWinhanceScripts));
        OnPropertyChanged(nameof(MenuCloseWinhance));
    }

    private void InitializeVersionInfo()
    {
        try
        {
            var versionInfo = _versionService.GetCurrentVersion();
            VersionInfo = $"Winhance {versionInfo.Version}";
        }
        catch (Exception ex)
        {
            _logService.LogDebug($"[MoreMenuViewModel] Failed to get version info: {ex.Message}");
            VersionInfo = "Winhance";
        }
    }

    #region Localized Strings

    public string MenuReleases =>
        _localizationService.GetString("Menu_Releases") ?? "View releases on GitHub";

    public string MenuWinhanceLogs =>
        _localizationService.GetString("Menu_WinhanceLogs") ?? "Winhance Logs";

    public string MenuChangeHistory =>
        _localizationService.GetString("Menu_ChangeHistory") ?? "Change History";

    public string MenuWinhanceScripts =>
        _localizationService.GetString("Menu_WinhanceScripts") ?? "Winhance Scripts";

    public string MenuCloseWinhance =>
        _localizationService.GetString("Menu_CloseWinhance") ?? "Close Winhance";

    #endregion

    #region Commands

    [RelayCommand]
    private async Task OpenReleasesAsync()
    {
        try
        {
            await _processExecutor.ShellExecuteAsync(ProjectLinks.Releases);
        }
        catch (Exception ex)
        {
            _logService.LogError($"Failed to open GitHub releases: {ex.Message}", ex);
        }
    }

    [RelayCommand]
    private async Task OpenLogsAsync()
    {
        try
        {
            string logsFolder = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
                "Winhance",
                "Logs");

            if (!_fileSystemService.DirectoryExists(logsFolder))
            {
                _fileSystemService.CreateDirectory(logsFolder);
            }

            await _explorerWindowManager.OpenFolderAsync(logsFolder);
        }
        catch (Exception ex)
        {
            _logService.LogError($"Error opening logs folder: {ex.Message}", ex);
        }
    }

    [RelayCommand]
    private async Task OpenChangeHistoryAsync()
    {
        try
        {
            var path = _changeHistoryService.GetFilePath();
            await _processExecutor.ShellExecuteAsync(path);
        }
        catch (Exception ex)
        {
            _logService.LogError($"Failed to open change history file: {ex.Message}", ex);
        }
    }

    [RelayCommand]
    private async Task OpenScriptsAsync()
    {
        try
        {
            string scriptsFolder = ScriptPaths.ScriptsDirectory;

            if (!_fileSystemService.DirectoryExists(scriptsFolder))
            {
                _fileSystemService.CreateDirectory(scriptsFolder);
            }

            await _explorerWindowManager.OpenFolderAsync(scriptsFolder);
        }
        catch (Exception ex)
        {
            _logService.LogError($"Error opening scripts folder: {ex.Message}", ex);
        }
    }

    [RelayCommand]
    private async Task CloseApplicationAsync()
    {
        try
        {
            _logService.LogInformation("User requested application close from More menu");
            await _applicationCloseService.CheckOperationsAndCloseAsync();
        }
        catch (Exception ex)
        {
            _logService.LogError($"Error closing application: {ex.Message}", ex);
        }
    }

    #endregion
}
