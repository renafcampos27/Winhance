using System;
using System.Diagnostics;
using System.Reflection;
using Winhance.Core.Features.Common.Enums;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

/// <summary>Reads local application version metadata. This build has no self-updater.</summary>
public class VersionService : IVersionService
{
    private readonly ILogService _logService;

    public VersionService(ILogService logService)
    {
        _logService = logService;
    }

    public VersionInfo GetCurrentVersion()
    {
        try
        {
            // Get the assembly version
            Assembly assembly = Assembly.GetEntryAssembly() ?? Assembly.GetExecutingAssembly();
            string? location = assembly.Location;

            if (string.IsNullOrEmpty(location))
            {
                _logService.Log(LogLevel.Error, "Could not determine assembly location for version check");
                return CreateDefaultVersion();
            }

            // Get the InformationalVersion which can include the -beta tag
            FileVersionInfo versionInfo = FileVersionInfo.GetVersionInfo(location);
            string version = versionInfo.ProductVersion ?? versionInfo.FileVersion ?? "v0.0.0";

            // Trim any build metadata (anything after the + symbol)
            int plusIndex = version.IndexOf('+');
            if (plusIndex > 0)
            {
                version = version.Substring(0, plusIndex);
            }

            // If the version doesn't start with 'v', add it
            if (!version.StartsWith("v"))
            {
                version = $"v{version}";
            }

            return VersionInfo.FromTag(version);
        }
        catch (Exception ex)
        {
            _logService.Log(LogLevel.Error, $"Error getting current version: {ex.Message}", ex);
            return CreateDefaultVersion();
        }
    }

    private VersionInfo CreateDefaultVersion()
    {
        // Create a default version based on the current date
        DateTime now = DateTime.Now;
        string versionTag = $"v{now.Year - 2000:D2}.{now.Month:D2}.{now.Day:D2}";

        return new VersionInfo
        {
            Version = versionTag,
            ReleaseDate = now
        };
    }
}
