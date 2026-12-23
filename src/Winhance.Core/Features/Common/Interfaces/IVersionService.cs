using Winhance.Core.Features.Common.Models;

namespace Winhance.Core.Features.Common.Interfaces;

/// <summary>Provides the installed application's local version metadata.</summary>
public interface IVersionService
{
    VersionInfo GetCurrentVersion();
}
