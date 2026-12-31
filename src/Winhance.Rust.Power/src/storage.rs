use serde::de::IgnoredAny;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    ERROR_CANCELLED, ERROR_GEN_FAILURE, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    ReplaceFileW,
};

type VisitBytes = extern "system" fn(*const u8, usize) -> u32;
type ShouldCommit = extern "system" fn() -> u32;

pub fn reject_reparse_point(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            Err(io::Error::other("The settings path is redirected."))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn write_json_atomic(
    path: &Path,
    backup: Option<&Path>,
    bytes: &[u8],
    should_commit: impl FnOnce() -> bool,
) -> io::Result<()> {
    validate_json_object(bytes)?;

    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing directory"))?;
    if let Some(backup) = backup {
        if let Some(parent) = directory.parent() {
            reject_reparse_point(parent)?;
        }
        reject_reparse_point(directory)?;
        reject_reparse_point(backup)?;
    }
    reject_reparse_point(path)?;

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = directory.join(format!(
        ".winhance-{}-{stamp}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)?;

    let result = (|| {
        let written = output.write_all(bytes).and_then(|_| output.sync_all());
        drop(output);
        written?;
        // Never replace a configuration with a truncated or altered temporary file.
        if backup.is_none() && fs::read(&temporary)? != bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Configuration verification failed",
            ));
        }
        if !should_commit() {
            return Err(io::Error::from_raw_os_error(ERROR_CANCELLED as i32));
        }

        let source = wide(&temporary);
        let target = wide(path);
        let backup = backup.map(wide);
        let replaced = match backup.as_ref() {
            Some(backup) if path.try_exists()? => unsafe {
                ReplaceFileW(
                    target.as_ptr(),
                    source.as_ptr(),
                    backup.as_ptr(),
                    0,
                    null(),
                    null(),
                )
            },
            _ => {
                let flags = if backup.is_none() {
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
                } else {
                    MOVEFILE_WRITE_THROUGH
                };
                unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), flags) }
            }
        };
        if replaced == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

unsafe fn path_from_utf16(data: *const u16, len: usize) -> Option<PathBuf> {
    if data.is_null() || len == 0 || len > isize::MAX as usize / size_of::<u16>() {
        return None;
    }
    let units = unsafe { std::slice::from_raw_parts(data, len) };
    (!units.contains(&0)).then(|| PathBuf::from(OsString::from_wide(units)))
}

fn status(error: io::Error) -> u32 {
    if error.kind() == io::ErrorKind::InvalidData {
        return ERROR_INVALID_DATA;
    }
    error
        .raw_os_error()
        .map_or(ERROR_GEN_FAILURE, |code| code as u32)
}

/// # Safety
/// The caller must provide a readable UTF-16 path and keep the callback valid
/// for the call. The byte buffer passed to the callback is only valid during it.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_read_document(
    path: *const u16,
    path_len: usize,
    visit: Option<VisitBytes>,
) -> u32 {
    let (Some(path), Some(visit)) = (unsafe { path_from_utf16(path, path_len) }, visit) else {
        return ERROR_INVALID_PARAMETER;
    };
    match read_json_document(&path, true) {
        Ok(bytes) => visit(bytes.as_ptr(), bytes.len()),
        Err(error) => status(error),
    }
}

/// # Safety
/// The paths and contents must be readable for their respective lengths. The
/// callback must remain valid for the call. Pass null and zero for no backup.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_write_document(
    path: *const u16,
    path_len: usize,
    backup: *const u16,
    backup_len: usize,
    bytes: *const u8,
    len: usize,
    should_commit: Option<ShouldCommit>,
) -> u32 {
    let (Some(path), Some(should_commit)) =
        (unsafe { path_from_utf16(path, path_len) }, should_commit)
    else {
        return ERROR_INVALID_PARAMETER;
    };
    let backup = if backup.is_null() && backup_len == 0 {
        None
    } else {
        let Some(backup) = (unsafe { path_from_utf16(backup, backup_len) }) else {
            return ERROR_INVALID_PARAMETER;
        };
        Some(backup)
    };
    if bytes.is_null() || len > isize::MAX as usize {
        return ERROR_INVALID_PARAMETER;
    }
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len) };
    write_json_atomic(&path, backup.as_deref(), bytes, || should_commit() != 0)
        .map_or_else(status, |()| 0)
}

pub fn read_preferences(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    let mut found = read_preferences_document(path);
    // While another process saves, the file is missing or closed for a moment. The
    // copy beside it is one change older, so it only counts when that lasts.
    for _ in 0..8 {
        let passing = |error: &io::Error| {
            matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) || error.raw_os_error() == Some(32)
        };
        if !found.as_ref().is_err_and(passing) || !path.with_extension("json.bak").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        found = read_preferences_document(path);
    }
    match found {
        Ok(bytes) => Ok((bytes, false)),
        Err(primary) => match read_preferences_document(&path.with_extension("json.bak")) {
            Ok(bytes) => Ok((bytes, true)),
            Err(backup)
                if primary.kind() == io::ErrorKind::NotFound
                    && backup.kind() == io::ErrorKind::NotFound =>
            {
                Ok((b"{}".to_vec(), false))
            }
            Err(_) => Err(primary),
        },
    }
}

fn read_preferences_document(path: &Path) -> io::Result<Vec<u8>> {
    read_json_document(path, false)
}

fn read_json_document(path: &Path, strict: bool) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid configuration encoding");
    let bytes = fs::read(path)?;
    let bytes = if let Some(utf8) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if strict {
            std::str::from_utf8(utf8).map_err(|_| invalid())?;
        }
        utf8.to_vec()
    } else if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00])
        || bytes.starts_with(&[0x00, 0x00, 0xFE, 0xFF])
    {
        let little_endian = bytes[0] == 0xFF;
        let mut text = String::new();
        let (chunks, remainder) = bytes[4..].as_chunks::<4>();
        for &chunk in chunks {
            let code = if little_endian {
                u32::from_le_bytes(chunk)
            } else {
                u32::from_be_bytes(chunk)
            };
            if strict && char::from_u32(code).is_none() {
                return Err(invalid());
            }
            text.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        if strict && !remainder.is_empty() {
            return Err(invalid());
        }
        if !remainder.is_empty() {
            text.push(char::REPLACEMENT_CHARACTER);
        }
        text.into_bytes()
    } else if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let little_endian = bytes[0] == 0xFF;
        let (chunks, remainder) = bytes[2..].as_chunks::<2>();
        let units = chunks.iter().map(|&chunk| {
            if little_endian {
                u16::from_le_bytes(chunk)
            } else {
                u16::from_be_bytes(chunk)
            }
        });
        if strict
            && (!remainder.is_empty() || char::decode_utf16(units.clone()).any(|c| c.is_err()))
        {
            return Err(invalid());
        }
        char::decode_utf16(units)
            .map(|code| code.unwrap_or(char::REPLACEMENT_CHARACTER))
            .chain((!remainder.is_empty()).then_some(char::REPLACEMENT_CHARACTER))
            .collect::<String>()
            .into_bytes()
    } else if strict {
        std::str::from_utf8(&bytes).map_err(|_| invalid())?;
        bytes
    } else {
        String::from_utf8_lossy(&bytes).into_owned().into_bytes()
    };
    validate_json_object(&bytes)?;
    Ok(bytes)
}

fn validate_json_object(bytes: &[u8]) -> io::Result<()> {
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{') {
        // Parse without converting numbers or rebuilding the document.
        serde_json::from_slice::<IgnoredAny>(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "Expected a JSON object.",
    ))
}

/// # Safety
/// Provide a readable UTF-16 path, a writable recovery flag and a callback.
/// The callback must copy any buffer it needs to keep.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn winhance_read_preferences(
    path: *const u16,
    path_len: usize,
    recovered: *mut u32,
    visit: Option<VisitBytes>,
) -> u32 {
    let (Some(path), Some(visit)) = (unsafe { path_from_utf16(path, path_len) }, visit) else {
        return ERROR_INVALID_PARAMETER;
    };
    if recovered.is_null() {
        return ERROR_INVALID_PARAMETER;
    }
    match read_preferences(&path) {
        Ok((bytes, used_backup)) => {
            unsafe { recovered.write(u32::from(used_backup)) };
            visit(bytes.as_ptr(), bytes.len())
        }
        Err(error) => status(error),
    }
}

#[test]
fn cancelled_export_preserves_original_and_removes_temporary_file() {
    let dir = std::env::temp_dir().join(format!("winhance-cancel-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("old.winhance");
    fs::write(&path, b"{}").unwrap();
    let error = write_json_atomic(&path, None, br#"{"Version":"2.0"}"#, || false).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(ERROR_CANCELLED as i32));
    assert_eq!(fs::read(&path).unwrap(), b"{}");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

/// Windows takes the old file away a moment before the new one is there.
#[test]
fn a_reader_never_falls_back_to_the_copy_while_the_file_is_saved() {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let dir = std::env::temp_dir().join(format!("winhance-gap-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("UserPreferences.json");
    let copy = path.with_extension("json.bak");
    let save = |n: u32| {
        let bytes = format!("{{\"n\":{n}}}").into_bytes();
        write_json_atomic(&path, Some(&copy), &bytes, || true)
    };
    save(0).unwrap();
    save(1).unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for n in 2..400 {
                // A reader can hold the file for a moment. The app then tries again.
                let _ = save(n);
            }
            done.store(true, Relaxed);
        });
        let (mut reads, mut old) = (0, 0);
        while !done.load(Relaxed) {
            let (bytes, recovered) = read_preferences(&path).unwrap();
            assert!(bytes.starts_with(b"{\"n\":"));
            reads += 1;
            old += u32::from(recovered);
        }
        assert!(reads > 100, "{reads}");
        assert_eq!(old, 0, "of {reads}");
    });
    // A file that really is gone still leaves the copy.
    std::fs::remove_file(&path).unwrap();
    assert!(read_preferences(&path).unwrap().1);
    std::fs::remove_dir_all(dir).unwrap();
}
