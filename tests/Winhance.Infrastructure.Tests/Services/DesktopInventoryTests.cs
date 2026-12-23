using Microsoft.Win32;
using System.Diagnostics;
using Winhance.Infrastructure.Features.Common.Services;
using Winhance.Infrastructure.Features.SoftwareApps.Services;
using Xunit;
using Xunit.Abstractions;
using static Winhance.Infrastructure.Features.SoftwareApps.Services.AppStatusDiscoveryService;

namespace Winhance.Infrastructure.Tests.Services;

public class DesktopInventoryTests(ITestOutputHelper output)
{
    private static RegistryUninstallInfo Legacy(RegistryKey parent)
    {
        var data = new RegistryUninstallInfo(new(StringComparer.OrdinalIgnoreCase),
            new(StringComparer.OrdinalIgnoreCase), new(StringComparer.OrdinalIgnoreCase));
        foreach (var name in parent.GetSubKeyNames())
        {
            using var key = parent.OpenSubKey(name);
            if (key == null) continue;
            data.AllKeyNames.Add(name);
            if (key.GetValue("SystemComponent") is 1) continue;
            data.KeyNames.Add(name);
            if (key.GetValue("DisplayName") is string text && text.Length != 0) data.DisplayNames.Add(text);
        }
        return data;
    }

    private static void Compare(RegistryKey parent)
    {
        var expected = Legacy(parent);
        var actual = DesktopInventory.TryRead(parent);
        Assert.NotNull(actual);
        Assert.True(expected.AllKeyNames.SetEquals(actual.AllKeyNames));
        Assert.True(expected.KeyNames.SetEquals(actual.KeyNames));
        Assert.True(expected.DisplayNames.SetEquals(actual.DisplayNames));
    }

    [Fact]
    public void SyntheticEntriesMatchWithHiddenMissingDuplicateAndExpandedNames()
    {
        var path = @"Software\WinhanceInventory-" + Guid.NewGuid().ToString("N");
        string[] names = ["hidden", "empty", "first", "second", "long", "expanded"];
        using var parent = Registry.CurrentUser.CreateSubKey(path, true, RegistryOptions.Volatile);
        try
        {
            foreach (var name in names)
            {
                using var key = parent.CreateSubKey(name, true, RegistryOptions.Volatile);
                if (name == "hidden") key.SetValue("SystemComponent", 1);
                if (name == "empty") continue;
                if (name == "expanded") key.SetValue("DisplayName", "%SystemRoot%", RegistryValueKind.ExpandString);
                else key.SetValue("DisplayName", name == "long" ? new string('ã', 600) : "Cópia");
            }
            Compare(parent);
        }
        finally
        {
            foreach (var name in names) parent.DeleteSubKey(name, false);
            parent.Close();
            Registry.CurrentUser.DeleteSubKey(path);
        }
    }

    [Fact]
    public void RemovalAliasesAreUniqueWithoutLosingProviderPriority()
    {
        var plan = RustAppData.TryPlanRemoval([
            new() { Id="a", Name="A", Description="", AppxPackageName=["OneNote","Alias"] },
            new() { Id="b", Name="B", Description="", AppxPackageName=["onenote","Other","Alias"] },
            new() { Id="c", Name="C", Description="", OptionalFeatureName="Alias", AppxPackageName=["Ignored"] }
        ]);
        Assert.NotNull(plan);
        Assert.Equal(new[] {"OneNote","Alias","Other"}, plan.Packages);
        Assert.Equal(new[] {"Alias"}, plan.OptionalFeatures);
        Assert.Single(plan.SpecialApps);
    }

    [Fact]
    public void WindowsDesktopInventoryMatchesPerRoot()
    {
        const string path = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        using var machine = Registry.LocalMachine.OpenSubKey(path);
        using var wow = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall");
        using var user = Registry.CurrentUser.OpenSubKey(path);
        var roots = new[] { machine, wow, user }.OfType<RegistryKey>().ToArray();
        Assert.NotEmpty(roots);
        foreach (var root in roots) Compare(root);
        output.WriteLine($"Roots={roots.Length} entries={roots.Sum(r => r.SubKeyCount)}");
        var old = new List<double>();
        var next = new List<double>();
        void Run(bool native)
        {
            var start = Stopwatch.GetTimestamp();
            foreach (var root in roots)
            {
                if (native) Assert.NotNull(DesktopInventory.TryRead(root));
                else Legacy(root);
            }
            (native ? next : old).Add(Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        }
        for (int i = 0; i < 11; i++) { Run(i % 2 == 0); Run(i % 2 != 0); }
        output.WriteLine($"Inventory median ms old={old.Order().ElementAt(5):F3} new={next.Order().ElementAt(5):F3}");
    }
}
