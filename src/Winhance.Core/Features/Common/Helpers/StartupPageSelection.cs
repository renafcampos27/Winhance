namespace Winhance.Core.Features.Common.Helpers;

/// <summary>Restore a supported, user-visited section without opening heavy tools by default.</summary>
public static class StartupPageSelection
{
    public const string PreferenceKey = "LastNavigationPage";
    public static string Resolve(string? savedTag) => savedTag switch
    {
        "SoftwareApps" or "Optimize" or "Customize" or "Settings" => savedTag,
        _ => "Settings"
    };
}
