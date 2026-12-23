using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Security.AccessControl;
using System.Xml.Linq;
using System.IO;
using Winhance.Core.Features.Common.Native;
using Winhance.Core.Features.Common.Services;

namespace Winhance.UI.Helpers;

/// <summary>A visible Startup shortcut launches a demand-only, protected elevated task.</summary>
internal static class ResidentStartup
{
    private const int TaskNotFound = unchecked((int)0x80070002);
    private static string GetTaskName(string sid) => "Winhance_ElevatedResident_" + sid;

    internal static object? FindTask(object taskFolder, string taskName)
    {
        try { return ((dynamic)taskFolder).GetTask(taskName); }
        // COM can map this HRESULT to FileNotFoundException instead of COMException.
        catch (Exception ex) when (ex.HResult == TaskNotFound) { return null; }
    }

    private static string? GetShortcutPath()
    {
        var startupFolder = Environment.GetFolderPath(Environment.SpecialFolder.Startup,
            Environment.SpecialFolderOption.DoNotVerify);
        return string.IsNullOrWhiteSpace(startupFolder) ? null : Path.Combine(startupFolder, "Winhance.lnk");
    }

    internal static bool HasStartupEntry => File.Exists(GetShortcutPath());

    internal static int RegisterFromInstaller()
    {
        try
        {
            if (!IsInteractiveUser()) return 2;

            SetEnabled(true);
            return HasStartupEntry ? 0 : 1;
        }
        catch (IdentityNotMappedException) { return 2; }
        catch (Exception ex)
        {
            StartupLogger.Log("ResidentStartup", $"Install-time registration failed: {ex}");
            return 1;
        }
    }

    internal static bool IsInteractiveUser()
    {
        using var identity = WindowsIdentity.GetCurrent();
        var user = ReadSessionAccount(UserTokenApi.WTS_INFO_CLASS.WTSUserName);
        if (string.IsNullOrWhiteSpace(user)) return false;
        var domain = ReadSessionAccount(UserTokenApi.WTS_INFO_CLASS.WTSDomainName);
        var account = string.IsNullOrWhiteSpace(domain) ? new NTAccount(user) : new NTAccount(domain, user);
        return account.Translate(typeof(SecurityIdentifier)).Equals(identity.User);
    }

    private static string? ReadSessionAccount(UserTokenApi.WTS_INFO_CLASS field)
    {
        const uint currentSession = uint.MaxValue;
        if (!UserTokenApi.WTSQuerySessionInformationW(IntPtr.Zero, currentSession, field,
            out var buffer, out var size)) return null;
        try { return size > 0 ? Marshal.PtrToStringUni(buffer) : null; }
        finally { UserTokenApi.WTSFreeMemory(buffer); }
    }

    internal static bool ShouldMigrateLegacyTask(string xml, bool enabled)
    {
        if (!enabled) return false;
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        return XDocument.Parse(xml).Descendants(ns + "LogonTrigger")
            .Any(t => !string.Equals(t.Element(ns + "Enabled")?.Value, "false", StringComparison.OrdinalIgnoreCase));
    }

    internal static string CreateTaskXml(string executable, string sid)
    {
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        return new XDocument(new XElement(ns + "Task", new XAttribute("version", "1.2"),
            new XElement(ns + "RegistrationInfo", new XElement(ns + "Description", "Winhance startup, controlled by the Winhance shortcut in Startup apps.")),
            new XElement(ns + "Triggers"),
            new XElement(ns + "Principals", new XElement(ns + "Principal", new XAttribute("id", "WinhanceUser"),
                new XElement(ns + "UserId", sid), new XElement(ns + "LogonType", "InteractiveToken"),
                new XElement(ns + "RunLevel", "HighestAvailable"))),
            new XElement(ns + "Settings", new XElement(ns + "MultipleInstancesPolicy", "IgnoreNew"),
                new XElement(ns + "DisallowStartIfOnBatteries", false), new XElement(ns + "StopIfGoingOnBatteries", false),
                new XElement(ns + "AllowStartOnDemand", true), new XElement(ns + "Enabled", true),
                new XElement(ns + "ExecutionTimeLimit", "PT0S"),
                new XElement(ns + "Priority", 4)), // Normal CPU/I/O/memory priority for an interactive app.
            new XElement(ns + "Actions", new XAttribute("Context", "WinhanceUser"), new XElement(ns + "Exec",
                new XElement(ns + "Command", executable), new XElement(ns + "Arguments", "--background --start-at-logon"),
                new XElement(ns + "WorkingDirectory", Path.GetDirectoryName(executable) ?? ""))))).ToString();
    }

    // Called only for an existing legacy logon trigger, never to undo a user's disabled/deleted Startup entry.
    internal static void MigrateLegacyRegistration()
    {
        using var identity = WindowsIdentity.GetCurrent();
        if (identity.User is not { } user) return;
        dynamic? service = null, folder = null, task = null;
        bool legacy = false;
        try
        {
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service")!)!;
            service.Connect(); folder = service.GetFolder("\\");
            task = FindTask((object)folder, GetTaskName(user.Value));
            if (task is not null)
                legacy = ShouldMigrateLegacyTask((string)task.Xml, (bool)task.Enabled);
        }
        finally { Release(task, folder, service); }
        if (legacy) SetEnabled(true);
    }

    public static void SetEnabled(bool enabled)
    {
        using var identity = WindowsIdentity.GetCurrent();
        if (!new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator))
            throw new InvalidOperationException("Administrator elevation is required to change automatic startup.");
        var executable = Environment.ProcessPath ?? throw new InvalidOperationException("Cannot locate Winhance.");
        if (enabled && !IsProtectedInstallPath(executable))
            throw new ResidentStartupException("Resident_InstallRequired");
        var sid = identity.User?.Value ?? throw new InvalidOperationException("Cannot identify the signed-in account.");
        var taskName = GetTaskName(sid);
        var shortcutPath = GetShortcutPath() ?? throw new ResidentStartupException("Resident_StartupFolderUnavailable");
        dynamic? service = null, folder = null, previous = null, registered = null;
        string? previousXml = null;
        string? previousSecurity = null;
        byte[]? previousShortcut = null;
        bool taskChanged = false;
        bool shortcutChanged = false;
        var stage = "Resident_ShortcutError";
        try
        {
            if (File.Exists(shortcutPath)) previousShortcut = File.ReadAllBytes(shortcutPath);
            stage = "Resident_SchedulerError";
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service")!)!;
            service.Connect(); folder = service.GetFolder("\\");
            previous = FindTask((object)folder, taskName);
            if (previous is not null)
            {
                previousXml = previous.Xml;
                previousSecurity = previous.GetSecurityDescriptor(4); // DACL
            }
            if (!enabled)
            {
                stage = "Resident_ShortcutError";
                if (previousShortcut != null)
                {
                    File.Delete(shortcutPath);
                    shortcutChanged = true;
                }
                stage = "Resident_SchedulerError";
                if (previousXml != null) folder!.DeleteTask(taskName, 0);
                return;
            }
            // Users can run this task, but only administrators/System may modify its elevated action.
            var sddl = $"D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGX;;;{sid})";
            registered = folder.RegisterTask(taskName, CreateTaskXml(executable, sid), 6, sid, null, 3, sddl);
            taskChanged = true;
            if (registered is null || !(bool)registered.Enabled)
                throw new InvalidOperationException("The registered startup task is unavailable or disabled.");
            stage = "Resident_ShortcutError";
            WriteShortcut(executable, shortcutPath, taskName);
        }
        catch (Exception ex)
        {
            try
            {
                if (taskChanged && folder is not null)
                {
                    if (previousXml == null) folder.DeleteTask(taskName, 0);
                    else
                    {
                        object restored = folder.RegisterTask(taskName, previousXml, 6, sid, null, 3, previousSecurity);
                        Release(restored);
                    }
                }
                if (shortcutChanged && previousShortcut != null) File.WriteAllBytes(shortcutPath, previousShortcut);
            }
            catch (Exception rollbackError)
            {
                throw new ResidentStartupException("Resident_RollbackError", new AggregateException(ex, rollbackError));
            }
            throw new ResidentStartupException(stage, ex);
        }
        finally { Release(registered, previous, folder, service); }
    }

    internal static void WriteShortcut(string executable, string shortcutPath, string taskName)
    {
        dynamic? shell = null, shortcut = null;
        var directory = Path.GetDirectoryName(shortcutPath)!;
        Directory.CreateDirectory(directory);
        var temporary = Path.Combine(directory, $".Winhance-{Guid.NewGuid():N}.lnk");
        try
        {
            shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
            shortcut = shell.CreateShortcut(temporary);
            shortcut.TargetPath = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "schtasks.exe");
            shortcut.Arguments = $"/Run /TN \"{taskName}\"";
            shortcut.WorkingDirectory = Path.GetDirectoryName(executable);
            shortcut.IconLocation = executable + ",0";
            shortcut.Description = "Winhance";
            shortcut.WindowStyle = 7; // Minimized, without taking focus.
            shortcut.Save();
            File.Move(temporary, shortcutPath, true);
        }
        finally { Release(shortcut, shell); if (File.Exists(temporary)) File.Delete(temporary); }
    }

    private static void Release(params object?[] items)
    {
        foreach (var item in items)
            if (item != null && Marshal.IsComObject(item)) Marshal.ReleaseComObject(item);
    }

    internal static bool IsProtectedInstallPath(string executable)
    {
        var full = System.IO.Path.GetFullPath(executable);
        var roots = new[] { Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86) };
        if (!roots.Any(root => !string.IsNullOrEmpty(root) && full.StartsWith(root.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase))) return false;
        if ((System.IO.File.GetAttributes(full) & System.IO.FileAttributes.ReparsePoint) != 0) return false;
        if (!HasProtectedAcl(new System.IO.FileInfo(full).GetAccessControl())) return false;
        // Reject junctions/symlinks and writable ACLs in the installation ancestry.
        for (var directory = new System.IO.FileInfo(full).Directory; directory != null; directory = directory.Parent)
        {
            if ((directory.Attributes & System.IO.FileAttributes.ReparsePoint) != 0) return false;
            if (!HasProtectedAcl(directory.GetAccessControl())) return false;
            if (roots.Any(root => string.Equals(root.TrimEnd('\\'), directory.FullName.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))) break;
        }
        return System.IO.File.Exists(full);
    }
    internal static bool HasProtectedAcl(FileSystemSecurity security)
    {
        var trusted = new[] { "S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464" };
        if (!trusted.Contains(security.GetOwner(typeof(SecurityIdentifier))?.Value)) return false;
        const FileSystemRights writes = FileSystemRights.WriteData | FileSystemRights.AppendData |
            FileSystemRights.WriteExtendedAttributes | FileSystemRights.WriteAttributes | FileSystemRights.Delete |
            FileSystemRights.ChangePermissions | FileSystemRights.TakeOwnership | FileSystemRights.DeleteSubdirectoriesAndFiles |
            (FileSystemRights)0x50000000; // GENERIC_WRITE and GENERIC_ALL
        if (new RawSecurityDescriptor(security.GetSecurityDescriptorBinaryForm(), 0).DiscretionaryAcl == null)
            return false;
        foreach (FileSystemAccessRule rule in security.GetAccessRules(true, true, typeof(SecurityIdentifier)))
            // Inherit-only entries apply to children, whose ACLs are checked separately.
            if ((rule.PropagationFlags & PropagationFlags.InheritOnly) == 0 &&
                rule.AccessControlType == AccessControlType.Allow && (rule.FileSystemRights & writes) != 0 &&
                !trusted.Contains(rule.IdentityReference.Value)) return false;
        return true;
    }
}

internal sealed class ResidentStartupException(string localizationKey, Exception? innerException = null)
    : InvalidOperationException(localizationKey, innerException)
{
    internal string LocalizationKey { get; } = localizationKey;
}
