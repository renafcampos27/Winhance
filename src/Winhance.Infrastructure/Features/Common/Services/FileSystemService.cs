using System.IO;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Threading;
using System.Threading.Tasks;
using Winhance.Core.Features.Common.Constants;
using Winhance.Core.Features.Common.Interfaces;

namespace Winhance.Infrastructure.Features.Common.Services;

/// <summary>
/// Local filesystem operations, including native persistence for application data.
/// </summary>
public class FileSystemService : IFileSystemService
{
    public bool IsPathProtectedForElevation(string path)
    {
        try
        {
            var file = new FileInfo(Path.GetFullPath(path));
            var roots = new[] { Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
                Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData) };
            if (!file.Exists || (file.Attributes & FileAttributes.ReparsePoint) != 0 ||
                !roots.Any(root => !string.IsNullOrEmpty(root) && file.FullName.StartsWith(root.TrimEnd('\\') + "\\", StringComparison.OrdinalIgnoreCase))) return false;
            if (!IsTrustedAcl(file.GetAccessControl())) return false;
            for (var directory = file.Directory; directory != null; directory = directory.Parent)
            {
                if ((directory.Attributes & FileAttributes.ReparsePoint) != 0) return false;
                // ProgramData permits creation of new children, so trust starts at the product directory.
                if (roots.Any(root => string.Equals(root.TrimEnd('\\'), directory.FullName.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))) break;
                if (!IsTrustedAcl(directory.GetAccessControl())) return false;
            }
            return true;
        }
        catch { return false; }
    }
    private static bool IsTrustedAcl(FileSystemSecurity security)
    {
        var trusted = new[] { "S-1-5-18", "S-1-5-32-544", "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464" };
        if (!trusted.Contains(security.GetOwner(typeof(SecurityIdentifier))?.Value)) return false;
        const FileSystemRights writes = FileSystemRights.WriteData | FileSystemRights.AppendData |
            FileSystemRights.WriteExtendedAttributes | FileSystemRights.WriteAttributes | FileSystemRights.Delete |
            FileSystemRights.ChangePermissions | FileSystemRights.TakeOwnership | FileSystemRights.DeleteSubdirectoriesAndFiles;
        foreach (FileSystemAccessRule rule in security.GetAccessRules(true, true, typeof(SecurityIdentifier)))
            if (rule.AccessControlType == AccessControlType.Allow && (rule.FileSystemRights & writes) != 0 && !trusted.Contains(rule.IdentityReference.Value)) return false;
        return true;
    }

    // File operations
    public bool FileExists(string path) => File.Exists(path);
    public string ReadAllText(string path) => File.ReadAllText(path);
    public async Task<string> ReadAllTextAsync(string path, CancellationToken ct = default)
    {
        if (IsWinhanceConfiguration(path))
        {
            var contents = await Task.Run(() => RustAppData.TryReadConfiguration(path), ct).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (contents != null) return contents;
        }
        return await File.ReadAllTextAsync(path, ct).ConfigureAwait(false);
    }
    public void WriteAllText(string path, string contents) => File.WriteAllText(path, contents);
    public void AppendAllText(string path, string contents, System.Text.Encoding encoding) =>
        File.AppendAllText(path, contents, encoding);
    public async Task WriteAllTextAsync(string path, string contents, CancellationToken ct = default)
    {
        if (IsWinhanceConfiguration(path))
        {
            await WriteAtomicCoreAsync(path, contents, null, ct).ConfigureAwait(false);
            return;
        }
        await File.WriteAllTextAsync(path, contents, ct).ConfigureAwait(false);
    }

    private static bool IsWinhanceConfiguration(string path) =>
        string.Equals(Path.GetExtension(path), ConfigFileConstants.FileExtension, StringComparison.OrdinalIgnoreCase);
    public Task<byte[]> ReadAllBytesAsync(string path, CancellationToken ct = default) => File.ReadAllBytesAsync(path, ct);
    public Task WriteAllBytesAsync(string path, byte[] bytes, CancellationToken ct = default) => File.WriteAllBytesAsync(path, bytes, ct);
    public Task WriteAllTextAtomicAsync(string path, string contents, string backupPath, CancellationToken ct = default) =>
        WriteAtomicCoreAsync(path, contents, backupPath, ct);

    private static async Task WriteAtomicCoreAsync(string path, string contents, string? backupPath, CancellationToken ct)
    {
        if (await Task.Run(() => RustAppData.TryWriteDocument(path, contents, backupPath, ct), ct).ConfigureAwait(false))
            return;

        // Same directory ensures replacement stays on the same volume.
        var temporary = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            await using (var stream = new FileStream(temporary, FileMode.CreateNew, FileAccess.Write, FileShare.None,
                4096, FileOptions.Asynchronous | FileOptions.WriteThrough))
            {
                var bytes = System.Text.Encoding.UTF8.GetBytes(contents);
                await stream.WriteAsync(bytes, ct).ConfigureAwait(false);
                await stream.FlushAsync(ct).ConfigureAwait(false);
                stream.Flush(flushToDisk: true);
            }
            using var validated = System.Text.Json.JsonDocument.Parse(await File.ReadAllTextAsync(temporary, ct).ConfigureAwait(false));
            if (validated.RootElement.ValueKind != System.Text.Json.JsonValueKind.Object)
                throw new InvalidDataException("Preferences must be a JSON object.");
            ct.ThrowIfCancellationRequested();
            if (File.Exists(path)) File.Replace(temporary, path, backupPath);
            else File.Move(temporary, path);
        }
        finally { if (File.Exists(temporary)) File.Delete(temporary); }
    }

    public void DeleteFile(string path) => File.Delete(path);
    public void CopyFile(string source, string destination, bool overwrite = false) => File.Copy(source, destination, overwrite);
    public void MoveFile(string source, string destination) => File.Move(source, destination);
    public string ReadAllText(string path, System.Text.Encoding encoding) => File.ReadAllText(path, encoding);
    public long GetFileSize(string path) => new FileInfo(path).Length;
    public void SetFileAttributes(string path, FileAttributes attributes) => new FileInfo(path).Attributes = attributes;
    public DateTime GetLastWriteTime(string path) => File.GetLastWriteTime(path);

    // Directory operations
    public bool DirectoryExists(string path) => Directory.Exists(path);
    public void CreateDirectory(string path) => Directory.CreateDirectory(path);
    public void DeleteDirectory(string path, bool recursive = false) => Directory.Delete(path, recursive);
    public string[] GetFiles(string path, string searchPattern = "*", SearchOption searchOption = SearchOption.TopDirectoryOnly)
        => Directory.GetFiles(path, searchPattern, searchOption);
    public string[] GetDirectories(string path, string searchPattern = "*", SearchOption searchOption = SearchOption.TopDirectoryOnly)
        => Directory.GetDirectories(path, searchPattern, searchOption);

    // Path operations
    public string GetTempPath() => Path.GetTempPath();
    public string CombinePath(params string[] paths) => Path.Combine(paths);
    public string GetFileName(string path) => Path.GetFileName(path);
    public string? GetDirectoryName(string path) => Path.GetDirectoryName(path);
    public string GetExtension(string path) => Path.GetExtension(path);
    public string GetFileNameWithoutExtension(string path) => Path.GetFileNameWithoutExtension(path);
    public string GetPathRoot(string path) => Path.GetPathRoot(path)!;
}
