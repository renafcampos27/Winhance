use crate::preferences::{Preferences, reject_reparse_point};
use crate::tray::known_folder;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramData};
use winhance_power::{Guid, visit_plans};

const LIMIT: u64 = 256 * 1024;

pub fn plan_changed(prefs: &Preferences, before: Guid, after: Guid, cause: &str) {
    let _ = append_change(prefs, before, after);
    record(&format!(
        "Plano: {} → {} · {cause}",
        plan_name(before),
        plan_name(after)
    ));
}

pub fn plan_name(plan: Guid) -> String {
    let mut found = plan.to_string();
    visit_plans(|id, name, _| {
        if *id == plan && !name.is_empty() {
            found = String::from_utf16_lossy(name);
        }
        *id != plan
    });
    found
}

/// Per-user log. ChangeHistory.txt is read-only without administrator rights.
pub fn energy_log() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_LocalAppData)?
        .join("Winhance")
        .join("EnergyHistory.txt"))
}

pub fn record(text: &str) {
    if cfg!(test) {
        return;
    }
    let _ = energy_log().and_then(|path| append(&path, "Histórico de energia do Winhance", text));
}
/// Changes made on the Privacy, Customize and Apps pages.
#[allow(dead_code)]
pub fn options_log() -> io::Result<PathBuf> {
    Ok(energy_log()?.with_file_name("OptionsHistory.txt"))
}
#[allow(dead_code)]
pub fn option(text: &str) {
    if cfg!(test) {
        return;
    }
    let _ = options_log().and_then(|path| append(&path, "Histórico de opções do Winhance", text));
}

fn append(path: &Path, heading: &str, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        reject_reparse_point(dir)?;
        fs::create_dir_all(dir)?;
    }
    reject_reparse_point(path)?;
    if fs::metadata(path).is_ok_and(|file| file.len() > LIMIT) {
        fs::rename(path, path.with_extension("old.txt"))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.len() == 0 {
        file.write_all(format!("\u{feff}{heading}\r\n\r\n").as_bytes())?;
    }
    let mut now = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut now) };
    // One write per line keeps the editor and the tray from mixing entries.
    file.write_all(
        format!(
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] {}\r\n",
            now.wYear,
            now.wMonth,
            now.wDay,
            now.wHour,
            now.wMinute,
            now.wSecond,
            text.replace(['\r', '\n'], " ")
        )
        .as_bytes(),
    )
}

#[test]
fn energy_log_appends_and_rotates() {
    let dir = std::env::temp_dir().join(format!(
        "winhance-log-{}-{}",
        std::process::id(),
        module_path!().replace("::", "-")
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("EnergyHistory.txt");
    append(&path, "Título", "um").unwrap();
    append(&path, "Título", "dois\nlinhas").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("] um\r\n[") && text.ends_with("] dois linhas\r\n"));
    fs::write(&path, vec![b'x'; LIMIT as usize + 1]).unwrap();
    append(&path, "Título", "novo").unwrap();
    assert!(fs::metadata(&path).unwrap().len() < 200);
    assert!(path.with_extension("old.txt").is_file());
    fs::remove_dir_all(dir).unwrap();
}

fn append_change(prefs: &Preferences, before: Guid, after: Guid) -> io::Result<()> {
    let dir = known_folder(&FOLDERID_ProgramData)?.join("Winhance");
    reject_reparse_point(&dir)?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("ChangeHistory.txt");
    reject_reparse_point(&path)?;
    let pt = prefs.data["Language"]
        .as_str()
        .is_some_and(|language| language.starts_with("pt"));
    let mut before_name = before.to_string();
    let mut after_name = after.to_string();
    visit_plans(|id, name, _| {
        if !name.is_empty() && *id == before {
            before_name = String::from_utf16_lossy(name);
        }
        if !name.is_empty() && *id == after {
            after_name = String::from_utf16_lossy(name);
        }
        true
    });

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if file.metadata()?.len() == 0 {
        let header = if pt {
            "Histórico de alterações efetuadas pelo Winhance."
        } else {
            "Changes made by Winhance are listed below (newest at the bottom)."
        };
        write!(file, "\u{feff}{header}\r\n\r\n")?;
    }
    let mut now = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut now) };
    let title = if pt {
        "Planos de energia"
    } else {
        "Power plans"
    };
    let before_name = before_name.replace(['\r', '\n'], " ");
    let after_name = after_name.replace(['\r', '\n'], " ");
    write!(
        file,
        "[{:04}-{:02}-{:02} {:02}:{:02}] {title}: {before_name} → {after_name}\r\n",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute
    )
}
