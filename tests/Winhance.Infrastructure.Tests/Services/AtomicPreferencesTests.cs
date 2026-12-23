using System.Text.Json;
using FluentAssertions;
using Moq;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Infrastructure.Features.Common.Services;
using Xunit;

namespace Winhance.Infrastructure.Tests.Services;

public sealed class AtomicPreferencesTests : IDisposable
{
    private readonly string _root = Path.Combine(Path.GetTempPath(), "WinhanceAuditTests", Guid.NewGuid().ToString("N"));
    private readonly FileSystemService _files = new();
    private string PreferencesPath => Path.Combine(_root, "Winhance", "Config", "UserPreferences.json");
    private UserPreferencesService Create()
    {
        var user = new Mock<IInteractiveUserService>();
        user.Setup(u => u.GetInteractiveUserFolderPath(Environment.SpecialFolder.LocalApplicationData)).Returns(_root);
        Directory.CreateDirectory(Path.GetDirectoryName(PreferencesPath)!);
        return new(Mock.Of<ILogService>(), user.Object, _files);
    }
    [Fact] public async Task SavingTwice_KeepsPreviousCompleteJsonAsBackup()
    {
        var service = Create();
        (await service.SetPreferenceAsync("Theme", "Light")).Success.Should().BeTrue();
        (await service.SetPreferenceAsync("Theme", "Dark")).Success.Should().BeTrue();
        using var current = JsonDocument.Parse(await File.ReadAllTextAsync(PreferencesPath));
        using var backup = JsonDocument.Parse(await File.ReadAllTextAsync(PreferencesPath + ".bak"));
        current.RootElement.GetProperty("Theme").GetString().Should().Be("Dark");
        backup.RootElement.GetProperty("Theme").GetString().Should().Be("Light");
    }
    [Fact] public async Task CorruptFileWithNoBackup_IsNeverOverwritten()
    {
        var service = Create(); await File.WriteAllTextAsync(PreferencesPath, "{broken");
        (await service.SetPreferenceAsync("Theme", "Dark")).Success.Should().BeFalse();
        (await service.SavePreferencesAsync(new())).Success.Should().BeFalse();
        (await File.ReadAllTextAsync(PreferencesPath)).Should().Be("{broken");
    }
    [Fact] public async Task BackupRecovery_PreservesOriginalDamageAndUnrelatedPreferences()
    {
        var service = Create(); await File.WriteAllTextAsync(PreferencesPath, "{broken");
        await File.WriteAllTextAsync(PreferencesPath + ".bak", "{\"Language\":\"pt\",\"Theme\":\"Dark\"}");
        (await service.SetPreferenceAsync("Theme", "Light")).Success.Should().BeTrue();
        (await service.GetPreferenceAsync("Language", "en")).Should().Be("pt");
        (await File.ReadAllTextAsync(PreferencesPath + ".bak")).Should().Contain("Dark");
        var damage = Directory.GetFiles(Path.GetDirectoryName(PreferencesPath)!, "*.corrupt-*").Single();
        (await File.ReadAllTextAsync(damage)).Should().Be("{broken");
    }
    [Fact] public async Task InvalidJsonAtomicWrite_PreservesPreviousFile()
    {
        Create(); await File.WriteAllTextAsync(PreferencesPath, "{\"Theme\":\"Dark\"}");
        var action = () => _files.WriteAllTextAtomicAsync(PreferencesPath, "{broken", PreferencesPath + ".bak");
        await action.Should().ThrowAsync<JsonException>();
        (await File.ReadAllTextAsync(PreferencesPath)).Should().Contain("Dark");
        Directory.GetFiles(Path.GetDirectoryName(PreferencesPath)!, "*.tmp").Should().BeEmpty();
    }
    [Fact] public async Task ConcurrentReadModifyWrite_AcrossInstancesDoesNotLoseKeys()
    {
        var services = new[] { Create(), Create() };
        var results = await Task.WhenAll(Enumerable.Range(0, 30).Select(i => services[i % 2].SetPreferenceAsync("key" + i, i)));
        results.Should().OnlyContain(r => r.Success);
        (await services[0].GetPreferencesAsync()).Should().HaveCount(30);
    }
    public void Dispose()
    {
        var safeRoot = Path.GetFullPath(Path.Combine(Path.GetTempPath(), "WinhanceAuditTests")) + Path.DirectorySeparatorChar;
        if (Path.GetFullPath(_root).StartsWith(safeRoot, StringComparison.OrdinalIgnoreCase) && Directory.Exists(_root))
            Directory.Delete(_root, true);
    }
}
