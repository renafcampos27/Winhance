using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Winhance.Core.Features.Common.Interfaces;
using Winhance.Core.Features.Common.Models;
using Winhance.Core.Features.SoftwareApps.Models;

namespace Winhance.Infrastructure.Features.Common.Services;

public class ScheduledTaskService(ILogService logService, IFileSystemService fileSystemService, Func<object>? taskServiceFactory = null, TimeProvider? clock = null) : IScheduledTaskService
{
    private readonly TimeProvider _clock = clock ?? TimeProvider.System;
    private readonly System.Collections.Concurrent.ConcurrentDictionary<string, long> _missing =
        new(StringComparer.OrdinalIgnoreCase);
    private enum TaskTriggerType
    {
        Startup = 8,
        Logon = 9
    }

    public async Task<OperationResult> RegisterScheduledTaskAsync(RemovalScript script)
    {
        return await Task.Run(async () =>
        {
            try
            {
                if (script?.ActualScriptPath == null)
                {
                    logService.LogError("Script or script path is null");
                    return OperationResult.Failed("Script or script path is null");
                }

                EnsureScriptFileExists(script);
                if (!fileSystemService.IsPathProtectedForElevation(script.ActualScriptPath))
                    return OperationResult.Failed("Removal scripts must be owned and writable only by Administrators or SYSTEM, without junctions or symbolic links.");

                var triggerType = script.RunOnStartup ? TaskTriggerType.Startup : TaskTriggerType.Logon;

                return await RegisterTaskInternal(script.Name, script.ActualScriptPath, null, triggerType).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                logService.LogError($"Error registering scheduled task for {script?.Name}", ex);
                return OperationResult.Failed(ex.Message, ex);
            }
        }).ConfigureAwait(false);
    }


    public async Task<OperationResult> UnregisterScheduledTaskAsync(string taskName)
    {
        return await Task.Run(() =>
        {
            dynamic? taskService = null;
            dynamic? folder = null;
            dynamic? existingTask = null;
            try
            {
                taskService = CreateTaskService();
                folder = GetWinhanceFolder(taskService);

                if (folder == null) return OperationResult.Succeeded();

                try
                {
                    existingTask = folder.GetTask(taskName);
                    if (existingTask != null)
                    {
                        folder.DeleteTask(taskName, 0);
                        logService.LogInformation($"Unregistered task: {taskName}");
                    }
                }
                catch (COMException ex) when ((uint)ex.HResult == 0x80070002)
                {
                    logService.Log(Core.Features.Common.Enums.LogLevel.Debug, $"[ScheduledTaskService] Task '{taskName}' is already absent.");
                }

                return OperationResult.Succeeded();
            }
            catch (Exception ex)
            {
                logService.LogError($"Error unregistering task: {taskName}", ex);
                return OperationResult.Failed(ex.Message, ex);
            }
            finally
            {
                ReleaseComObject(existingTask);
                ReleaseComObject(folder);
                ReleaseComObject(taskService);
            }
        }).ConfigureAwait(false);
    }

    public async Task<bool> IsTaskRegisteredAsync(string taskName)
    {
        return await Task.Run(() =>
        {
            dynamic? taskService = null;
            dynamic? folder = null;
            dynamic? task = null;
            try
            {
                taskService = CreateTaskService();
                folder = GetWinhanceFolder(taskService);

                if (folder == null) return false;

                task = folder.GetTask(taskName);
                return task != null;
            }
            catch (Exception ex)
            {
                logService.Log(Core.Features.Common.Enums.LogLevel.Debug, $"[ScheduledTaskService] Task '{taskName}' not registered: {ex.Message}");
                return false;
            }
            finally
            {
                ReleaseComObject(task);
                ReleaseComObject(folder);
                ReleaseComObject(taskService);
            }
        }).ConfigureAwait(false);
    }

    public async Task<OperationResult> RunScheduledTaskAsync(string taskName)
    {
        return await Task.Run(() =>
        {
            dynamic? taskService = null;
            dynamic? folder = null;
            dynamic? task = null;
            try
            {
                taskService = CreateTaskService();
                folder = GetWinhanceFolder(taskService);

                if (folder == null)
                {
                    logService.LogError($"Winhance task folder not found when trying to run: {taskName}");
                    return OperationResult.Failed("Winhance task folder not found");
                }

                task = folder.GetTask(taskName);
                if (task == null)
                {
                    logService.LogError($"Task not found: {taskName}");
                    return OperationResult.Failed($"Task not found: {taskName}");
                }

                task.Run(null);
                logService.LogInformation($"Started task: {taskName}");
                return OperationResult.Succeeded();
            }
            catch (Exception ex)
            {
                logService.LogError($"Error running task: {taskName}", ex);
                return OperationResult.Failed(ex.Message, ex);
            }
            finally
            {
                ReleaseComObject(task);
                ReleaseComObject(folder);
                ReleaseComObject(taskService);
            }
        }).ConfigureAwait(false);
    }

    public async Task<OperationResult> CreateUserLogonTaskAsync(string taskName, string command, string username, bool deleteAfterRun = true)
    {
        return await Task.Run(async () =>
        {
            try
            {
                return await RegisterTaskInternal(taskName, null, username, TaskTriggerType.Logon, command).ConfigureAwait(false);
            }
            catch (Exception ex)
            {
                logService.LogError($"Error creating user logon task: {taskName}", ex);
                return OperationResult.Failed(ex.Message, ex);
            }
        }).ConfigureAwait(false);
    }

    private async Task<OperationResult> RegisterTaskInternal(string taskName, string? scriptPath, string? username, TaskTriggerType triggerType, string? command = null)
    {
        dynamic? taskService = null;
        dynamic? folder = null;
        dynamic? taskDefinition = null;
        dynamic? registeredTask = null;
        try
        {
            taskService = CreateTaskService();
            folder = GetOrCreateWinhanceFolder(taskService);

            taskDefinition = CreateTaskDefinition(taskService, scriptPath, command, username, triggerType);

            registeredTask = folder.RegisterTaskDefinition(
                taskName,
                taskDefinition,
                6, // TASK_CREATE_OR_UPDATE
                username,
                null, // password
                username != null ? 3 : 5, // TASK_LOGON_INTERACTIVE_TOKEN or TASK_LOGON_SERVICE_ACCOUNT
                null
            );

            if (registeredTask == null)
                return OperationResult.Failed("The scheduler did not return a registered task.");
            _missing.Clear();
            logService.LogInformation($"Registered task: {taskName} as {username ?? "SYSTEM"}");
            return OperationResult.Succeeded();
        }
        finally
        {
            ReleaseComObject(registeredTask);
            ReleaseComObject(taskDefinition);
            ReleaseComObject(folder);
            ReleaseComObject(taskService);
        }
    }

    private dynamic CreateTaskService()
    {
        if (taskServiceFactory != null) return taskServiceFactory();
        Type taskSchedulerType = Type.GetTypeFromProgID("Schedule.Service")!;
        dynamic taskService = Activator.CreateInstance(taskSchedulerType)!;
        taskService.Connect();
        return taskService;
    }

    private static void ReleaseComObject(object? comObject)
    {
        if (comObject != null)
        {
            try { Marshal.ReleaseComObject(comObject); } catch { /* best-effort COM release */ }
        }
    }

    private dynamic GetOrCreateWinhanceFolder(dynamic taskService)
    {
        dynamic rootFolder = taskService.GetFolder("\\");
        try
        {
            return rootFolder.GetFolder("Winhance");
        }
        catch (Exception ex)
        {
            logService.Log(Core.Features.Common.Enums.LogLevel.Debug, $"[ScheduledTaskService] Winhance folder doesn't exist, creating: {ex.Message}");
            return rootFolder.CreateFolder("Winhance");
        }
        finally
        {
            ReleaseComObject(rootFolder);
        }
    }

    private dynamic? GetWinhanceFolder(dynamic taskService)
    {
        dynamic? rootFolder = null;
        try
        {
            rootFolder = taskService.GetFolder("\\");
            return rootFolder.GetFolder("Winhance");
        }
        catch (COMException ex) when ((uint)ex.HResult is 0x80070002 or 0x80070003)
        {
            logService.Log(Core.Features.Common.Enums.LogLevel.Debug, $"[ScheduledTaskService] Winhance folder not found: {ex.Message}");
            return null;
        }
        finally
        {
            ReleaseComObject(rootFolder);
        }
    }

    private dynamic CreateTaskDefinition(dynamic taskService, string scriptPath, string command, string username, TaskTriggerType triggerType)
    {
        var taskDefinition = taskService.NewTask(0);

        dynamic? settings = null;
        dynamic? triggers = null;
        dynamic? trigger = null;
        dynamic? actions = null;
        dynamic? action = null;
        dynamic? principal = null;
        try
        {
            // Settings
            settings = taskDefinition.Settings;
            settings.Enabled = true;
            settings.DisallowStartIfOnBatteries = false;
            settings.StopIfGoingOnBatteries = false;
            settings.AllowDemandStart = true;

            // Trigger
            triggers = taskDefinition.Triggers;
            trigger = triggers.Create((int)triggerType);
            trigger.Enabled = true;

            if (triggerType == TaskTriggerType.Logon && !string.IsNullOrEmpty(username))
            {
                trigger.UserId = username;
            }

            // Action
            actions = taskDefinition.Actions;
            action = actions.Create(0); // TASK_ACTION_EXEC
            action.Path = "powershell.exe";
            action.Arguments = scriptPath != null
                ? $"-ExecutionPolicy Bypass -NoProfile -Command \"iex([IO.File]::ReadAllText('{scriptPath.Replace("'", "''")}'))\""
                : command;

            // Principal
            principal = taskDefinition.Principal;
            if (!string.IsNullOrEmpty(username))
            {
                principal.UserId = username;
                principal.LogonType = 3; // TASK_LOGON_INTERACTIVE_TOKEN
                principal.RunLevel = 1; // Highest privileges
            }
            else
            {
                principal.UserId = "SYSTEM";
                principal.LogonType = 5;
                principal.RunLevel = 1;
            }

            return taskDefinition;
        }
        finally
        {
            ReleaseComObject(principal);
            ReleaseComObject(action);
            ReleaseComObject(actions);
            ReleaseComObject(trigger);
            ReleaseComObject(triggers);
            ReleaseComObject(settings);
        }
    }


    public async Task<OperationResult> EnableTaskAsync(string taskPath)
    {
        return await Task.Run(() => SetTaskEnabled(taskPath, true)).ConfigureAwait(false);
    }

    public async Task<OperationResult> DisableTaskAsync(string taskPath)
    {
        return await Task.Run(() => SetTaskEnabled(taskPath, false)).ConfigureAwait(false);
    }

    internal async Task<Dictionary<string, bool?>> ReadBatchAsync(IEnumerable<string> paths)
    {
        var result = new Dictionary<string, bool?>(StringComparer.OrdinalIgnoreCase);
        if (taskServiceFactory != null) return result;
        var pending = paths.Distinct(StringComparer.OrdinalIgnoreCase).Where(path =>
        {
            if (!_missing.TryGetValue(path, out var stamp) ||
                _clock.GetElapsedTime(stamp) >= TimeSpan.FromSeconds(30)) return true;
            result[path] = null;
            return false;
        }).ToArray();
        if (pending.Length == 0) return result;
        var rows = await Task.Run(() => RustWindowsQueries.Tasks(pending)).ConfigureAwait(false);
        if (rows == null) return result; // The caller queries unresolved entries using the managed scheduler.
        for (int i = 0; i < pending.Length; i++)
        {
            var path = pending[i];
            if (rows[i].Status == 0)
            {
                _missing.TryRemove(path, out _);
                result[path] = rows[i].State != 1;
            }
            else if (rows[i].Status is unchecked((int)0x80070002) or unchecked((int)0x80070003))
            {
                _missing[path] = _clock.GetTimestamp();
                result[path] = null;
            }
            // Access errors and transient failures remain uncached and use the existing diagnostic path.
        }
        return result;
    }

    public async Task<bool?> IsTaskEnabledAsync(string taskPath)
    {
        // Optional Windows components may be installed later. Cache only a
        // confirmed missing task/folder, never scheduler or permission failures.
        if (_missing.TryGetValue(taskPath, out var stamp) &&
            _clock.GetElapsedTime(stamp) < TimeSpan.FromSeconds(30)) return null;
        return await Task.Run(() =>
        {
            dynamic? taskService = null;
            dynamic? folder = null;
            dynamic? task = null;
            try
            {
                taskService = CreateTaskService();
                var (folderPath, taskName) = SplitTaskPath(taskPath);
                folder = taskService.GetFolder(folderPath);
                task = folder.GetTask(taskName);
                // State: 1 = Disabled, 3 = Ready, 4 = Running
                int state = (int)task.State;
                _missing.TryRemove(taskPath, out _);
                return (bool?)(state != 1);
            }
            catch (Exception ex) when (taskService != null && ex.HResult is unchecked((int)0x80070002) or unchecked((int)0x80070003))
            {
                _missing[taskPath] = _clock.GetTimestamp();
                return null;
            }
            catch (Exception ex)
            {
                logService.Log(Core.Features.Common.Enums.LogLevel.Warning,
                    $"Failed to query task state for {taskPath}: {ex.Message}");
                return null;
            }
            finally
            {
                ReleaseComObject(task);
                ReleaseComObject(folder);
                ReleaseComObject(taskService);
            }
        }).ConfigureAwait(false);
    }

    private OperationResult SetTaskEnabled(string taskPath, bool enabled)
    {
        dynamic? taskService = null;
        dynamic? folder = null;
        dynamic? task = null;
        try
        {
            taskService = CreateTaskService();
            var (folderPath, taskName) = SplitTaskPath(taskPath);
            folder = taskService.GetFolder(folderPath);
            task = folder.GetTask(taskName);
            task.Enabled = enabled;
            _missing.TryRemove(taskPath, out _);
            logService.LogInformation($"{(enabled ? "Enabled" : "Disabled")} task: {taskPath}");
            return OperationResult.Succeeded();
        }
        catch (Exception ex)
        {
            logService.Log(Core.Features.Common.Enums.LogLevel.Warning,
                $"Failed to {(enabled ? "enable" : "disable")} task {taskPath}: {ex.Message}");
            return OperationResult.Failed(ex.Message, ex);
        }
        finally
        {
            ReleaseComObject(task);
            ReleaseComObject(folder);
            ReleaseComObject(taskService);
        }
    }

    private static (string FolderPath, string TaskName) SplitTaskPath(string taskPath)
    {
        var lastSep = taskPath.LastIndexOf('\\');
        if (lastSep <= 0)
            return ("\\", taskPath.TrimStart('\\'));

        return (taskPath.Substring(0, lastSep), taskPath.Substring(lastSep + 1));
    }

    private void EnsureScriptFileExists(RemovalScript script)
    {
        if (!fileSystemService.FileExists(script.ActualScriptPath!) && !string.IsNullOrEmpty(script.Content))
        {
            string? directoryPath = fileSystemService.GetDirectoryName(script.ActualScriptPath!);
            if (directoryPath != null && !fileSystemService.DirectoryExists(directoryPath))
            {
                fileSystemService.CreateDirectory(directoryPath);
            }

            fileSystemService.WriteAllText(script.ActualScriptPath!, script.Content);
        }
    }

}
