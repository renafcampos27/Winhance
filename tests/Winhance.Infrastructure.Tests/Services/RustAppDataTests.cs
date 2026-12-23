using System.Text;
using System.Text.Json;
using FluentAssertions;
using Windows.Management.Deployment;
using Winhance.Core.Features.SoftwareApps.Models;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public sealed class RustAppDataTests
{
    [Fact]
    public async Task ConfigExportPreservesLegacyEncodingOnReadAndValuesOnReplacement()
    {
        var path = Path.Combine(Path.GetTempPath(), $"Winhance-Configuração-{Guid.NewGuid():N}.winhance");
        const string previous = """{"Version":"2.0","Label":"Equilibrado e poupança"}""";
        const string replacement = """{"Version":"2.0","Unrecognized":{"Number":123456789012345678901.12345}}""";
        var files = new FileSystemService();
        try
        {
            await File.WriteAllTextAsync(path, previous, Encoding.Unicode);
            RustAppData.TryReadConfiguration(path).Should().Be(previous);
            (await files.ReadAllTextAsync(path)).Should().Be(previous);
            await files.WriteAllTextAsync(path, replacement);
            (await File.ReadAllBytesAsync(path)).Should().Equal(Encoding.UTF8.GetBytes(replacement));

            var invalid = () => files.WriteAllTextAsync(path, "{broken");
            await invalid.Should().ThrowAsync<JsonException>();
            (await files.ReadAllTextAsync(path)).Should().Be(replacement);
        }
        finally
        {
            File.Delete(path);
        }
    }

    [Fact]
    public async Task PreferencesRecoverLegacyBackupWithExactStoredProfileData()
    {
        var directory = Directory.CreateTempSubdirectory("Winhance-Preferences-");
        var path = Path.Combine(directory.FullName, "UserPreferences.json");
        var backup = path + ".bak";
        var damaged = path + ".corrupt-original";
        const string json = """{"Profile":{"Label":"Poupança","Value":123456789012345678901.12345}}""";
        try
        {
            await File.WriteAllTextAsync(path, """{"Profile":""");
            await File.WriteAllTextAsync(backup, json, Encoding.BigEndianUnicode);

            var recovered = RustAppData.TryReadPreferences(path);
            recovered.Should().NotBeNull();
            recovered!.Value.Recovered.Should().BeTrue();
            recovered.Value.Json.Should().Be(json);

            RustAppData.TryWriteDocument(path, json, damaged, default).Should().BeTrue();
            (await File.ReadAllTextAsync(damaged)).Should().Be("""{"Profile":""");
            (await File.ReadAllTextAsync(backup)).Should().Be(json);
            RustAppData.TryReadPreferences(path).Should().Be((json, false));
        }
        finally
        {
            Directory.Delete(directory.FullName, recursive: true);
        }
    }

    [Fact]
    public void RemovalPlanPreservesProviderPriorityAndPackageAliases()
    {
        var plan = RustAppData.TryPlanRemoval(
        [
            new() { Id = "capability", Name = "Tool", Description = "", CapabilityName = "Example.Tool~~~~0.0.1.0", AppxPackageName = ["Ignored"] },
            new() { Id = "feature", Name = "Feature", Description = "", OptionalFeatureName = "ExampleFeature" },
            new() { Id = "store-app", Name = "OneNote", Description = "", AppxPackageName = ["Microsoft.Office.OneNote", "Microsoft.NoteAlias"] },
        ]);
        plan.Should().NotBeNull();
        plan!.Packages.Should().Equal("Microsoft.Office.OneNote", "Microsoft.NoteAlias");
        plan.Capabilities.Should().Equal("Example.Tool~~~~0.0.1.0");
        plan.OptionalFeatures.Should().Equal("ExampleFeature");
        plan.SpecialApps.Should().Equal("OneNote");
    }

    [Fact]
    public async Task AppxInventoryMatchesWindowsPackageManagerForCurrentUser()
    {
        await Task.Run(() =>
        {
            var native = RustAppData.TryReadAppx(default);
            native.Should().NotBeNull();
            var expected = new PackageManager().FindPackagesForUser("")
                .Select(package => package.Id.Name)
                .ToHashSet(StringComparer.OrdinalIgnoreCase);
            native.Should().BeEquivalentTo(expected);
        });
    }
}

