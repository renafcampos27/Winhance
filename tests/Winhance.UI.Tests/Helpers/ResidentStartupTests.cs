using System.IO;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Xml.Linq;
using FluentAssertions;
using Winhance.UI.Helpers;
using Xunit;

namespace Winhance.UI.Tests.Helpers;

public class ResidentStartupTests
{
    [Fact]
    public void FirstActivationCanLookUpMissingTaskInWindowsScheduler()
    {
        object? service = null, folder = null;
        try
        {
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service")!);
            ((dynamic)service!).Connect();
            folder = ((dynamic)service).GetFolder("\\");
            var missingTask = "Winhance_Test_" + Guid.NewGuid().ToString("N");

            ResidentStartup.FindTask(folder, missingTask).Should().BeNull();
        }
        finally
        {
            if (folder is not null) Marshal.ReleaseComObject(folder);
            if (service is not null) Marshal.ReleaseComObject(service);
        }
    }

    [Fact]
    public void FirstActivationWritesAWindowsShortcutEvenWhenStartupFolderIsMissing()
    {
        var temporary = Directory.CreateTempSubdirectory("Winhance-Startup-Test-");
        object? shell = null, shortcut = null;
        try
        {
            var path = Path.Combine(temporary.FullName, "Startup", "Winhance.lnk");
            var executable = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                "Winhance", "Winhance.exe");
            const string taskName = "Winhance_Test";

            ResidentStartup.WriteShortcut(executable, path, taskName);

            File.Exists(path).Should().BeTrue();
            shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!);
            shortcut = ((dynamic)shell!).CreateShortcut(path);
            ((string)((dynamic)shortcut).Arguments).Should().Be($"/Run /TN \"{taskName}\"");
            ((string)((dynamic)shortcut).TargetPath).Should().BeEquivalentTo(
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "schtasks.exe"));
        }
        finally
        {
            if (shortcut is not null) Marshal.ReleaseComObject(shortcut);
            if (shell is not null) Marshal.ReleaseComObject(shell);
            temporary.Delete(recursive: true);
        }
    }
    [Theory]
    [InlineData("D:(A;OICIIO;GA;;;CO)(A;;GA;;;BA)(A;;GRGX;;;BU)", true)]
    [InlineData("D:(A;;GA;;;BA)(A;;GW;;;BU)", false)]
    [InlineData("D:(A;;GA;;;BA)(A;;GA;;;BU)", false)]
    public void PermissionCheckIgnoresInheritanceTemplatesButRejectsEffectiveWrites(string dacl, bool expected)
    {
        var security = new DirectorySecurity();
        security.SetSecurityDescriptorSddlForm("O:BA" + dacl);
        ResidentStartup.HasProtectedAcl(security).Should().Be(expected);
    }

    [Fact]
    public void PermissionCheckAcceptsTheStandardProgramFilesPermissions()
    {
        var programFiles = new DirectoryInfo(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles));
        ResidentStartup.HasProtectedAcl(programFiles.GetAccessControl()).Should().BeTrue();
    }
    [Theory]
    [InlineData(true, true, true)]
    [InlineData(false, true, false)]
    [InlineData(true, false, false)]
    public void MigrationPreservesTasksOrLogonTriggersDisabledByTheUser(bool taskEnabled, bool triggerEnabled, bool expected)
    {
        var xml = $"<Task xmlns='http://schemas.microsoft.com/windows/2004/02/mit/task'><Triggers><LogonTrigger><Enabled>{triggerEnabled.ToString().ToLowerInvariant()}</Enabled></LogonTrigger></Triggers></Task>";
        ResidentStartup.ShouldMigrateLegacyTask(xml, taskEnabled).Should().Be(expected);
    }

    [Fact]
    public void DemandOnlyTaskDoesNotRecreateADeletedOrDisabledWindowsStartupEntry()
    {
        ResidentStartup.ShouldMigrateLegacyTask(ResidentStartup.CreateTaskXml(@"C:\Program Files\Winhance\Winhance.exe", "S-1-5-21-123-1001"), true)
            .Should().BeFalse();
    }
    [Fact]
    public void TaskIsDemandOnlySoDisablingWindowsStartupAlsoStopsAutomaticLaunch()
    {
        var task = XDocument.Parse(ResidentStartup.CreateTaskXml(@"C:\Program Files\Winhance\Winhance.exe", "S-1-5-21-123-1001"));
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        task.Descendants(ns + "Triggers").Single().Elements().Should().BeEmpty();
        task.Descendants(ns + "AllowStartOnDemand").Single().Value.Should().Be("true");
        task.Descendants(ns + "Arguments").Single().Value.Should().Be("--background --start-at-logon");
    }
    [Fact]
    public void ElevatedTaskUsesSignedInUserWithoutPasswordOrSystemAndPreservesQuotedXmlPaths()
    {
        var path = @"C:\Program Files\Winhance & Personal\Winhance.exe";
        var task = XDocument.Parse(ResidentStartup.CreateTaskXml(path, "S-1-5-21-123-1001"));
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        task.Descendants(ns + "UserId").Single().Value.Should().Be("S-1-5-21-123-1001");
        task.Descendants(ns + "LogonType").Single().Value.Should().Be("InteractiveToken");
        task.Descendants(ns + "RunLevel").Single().Value.Should().Be("HighestAvailable");
        task.Descendants(ns + "Command").Single().Value.Should().Be(path);
        task.Descendants(ns + "MultipleInstancesPolicy").Single().Value.Should().Be("IgnoreNew");
        task.Descendants(ns + "Priority").Single().Value.Should().Be("4");
    }
    [Fact]
    public void WindowsSchedulerAcceptsDefinitionWithoutRegisteringOrRunningIt()
    {
        object? service = null, definition = null;
        try
        {
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service")!);
            ((dynamic)service!).Connect();
            definition = ((dynamic)service).NewTask(0);
            var sid = System.Security.Principal.WindowsIdentity.GetCurrent().User!.Value;
            ((dynamic)definition).XmlText = ResidentStartup.CreateTaskXml(@"C:\Program Files\Winhance\Winhance.exe", sid);
            ((string)((dynamic)definition).XmlText).Should().Contain("InteractiveToken");
        }
        finally
        {
            foreach (var item in new[] { definition, service })
                if (item != null && System.Runtime.InteropServices.Marshal.IsComObject(item))
                    System.Runtime.InteropServices.Marshal.ReleaseComObject(item);
        }
    }

}
