use crate::preferences::{Preferences, reject_reparse_point};
use crate::tray::known_folder;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramData};
use windows_sys::core::w;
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
    let _ = energy_log().and_then(|path| append(&path, ENERGY, text));
}
/// Windows or another program often puts processor values back, sometimes every
/// few minutes. One line for each plan and day keeps the rest readable.
pub fn corrected(plan: Guid) {
    if cfg!(test) {
        return;
    }
    let name = plan_name(plan);
    let _ = energy_log().and_then(|path| {
        let _turn = Turn::take();
        mend_once(&path)?;
        let text = fs::read_to_string(&path).unwrap_or_default();
        let stamp = stamp();
        let (rest, count) = without_tally(&text, &stamp[..11], &name);
        if count > 0 {
            reject_reparse_point(&path)?;
            replace(&path, rest.as_bytes())?;
        }
        write_line(&path, ENERGY, &tally(&name, count + 1))
    });
}

/// The old file stays whole until the new one is on the disk.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    reject_reparse_point(path)?;
    let fresh = path.with_extension("new.txt");
    reject_reparse_point(&fresh)?;
    let mut file = File::create(&fresh)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&fresh, path)
}
/// When the PC loses power, Windows can leave empty bytes where the last lines
/// should be. They go, so that the next line starts on its own. That can only
/// have happened before this program started, so one look is enough.
fn mend_once(path: &Path) -> io::Result<()> {
    static SEEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let new = SEEN.lock().is_ok_and(|mut seen| {
        let new = !seen.iter().any(|known| known == path);
        if new {
            seen.push(path.into());
        }
        new
    });
    if new { mend(path) } else { Ok(()) }
}
fn mend(path: &Path) -> io::Result<()> {
    let old = match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        old => old?,
    };
    if !old.contains(&0) {
        return Ok(());
    }
    let mut whole: Vec<u8> = Vec::with_capacity(old.len());
    for part in old.split(|byte| *byte == 0).filter(|part| !part.is_empty()) {
        if whole.last().is_some_and(|byte| *byte != b'\n') {
            whole.extend(b"\r\n");
        }
        whole.extend(part);
    }
    if whole.last().is_some_and(|byte| *byte != b'\n') && old.ends_with(&[0]) {
        whole.extend(b"\r\n");
    }
    replace(path, &whole)
}

const TALLY: &str = ": valores do processador repostos ";
fn tally(name: &str, count: u32) -> String {
    let times = if count == 1 { "vez" } else { "vezes" };
    format!("{name}{TALLY}{count} {times} neste dia")
}
/// The log without the line of `name` for this day, and the count it had.
/// `day` is the start of a line, such as `[2026-12-29`.
fn without_tally(text: &str, day: &str, name: &str) -> (String, u32) {
    let mut count = 0;
    let start = format!("{name}{TALLY}");
    let keep = text.split_inclusive('\n').filter(|line| {
        let found = line
            .strip_prefix(day)
            .and_then(|line| line.split_once("] "))
            .and_then(|(_, line)| line.strip_prefix(&start))
            .and_then(|line| line.split(' ').next()?.parse::<u32>().ok());
        count += found.unwrap_or(0);
        found.is_none()
    });
    let rest = keep.collect();
    (rest, count)
}

/// The window and the icon write to the same file.
struct Turn(HANDLE);
impl Turn {
    fn take() -> Self {
        unsafe {
            let mutex = CreateMutexW(null(), 0, w!("Local\\WinhanceHistoryV1"));
            if !mutex.is_null() {
                WaitForSingleObject(mutex, 1000);
            }
            Self(mutex)
        }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
        }
    }
}

const ENERGY: &str = "Histórico de energia do Winhance";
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
    let _turn = Turn::take();
    // A line more matters more than a clean file.
    let _ = mend_once(path);
    write_line(path, heading, text)
}
fn write_line(path: &Path, heading: &str, text: &str) -> io::Result<()> {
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
    // One write per line keeps the editor and the tray from mixing entries.
    let text = text.replace(['\r', '\n'], " ");
    file.write_all(format!("{} {text}\r\n", stamp()).as_bytes())?;
    file.sync_data()
}
/// Such as 2026-12-29.
pub fn today() -> String {
    stamp()[1..11].to_owned()
}
fn stamp() -> String {
    let mut now = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut now) };
    format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}]",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond,
    )
}

#[test]
fn corrections_take_one_line_for_each_plan_and_day() {
    let old = "\u{feff}Título\r\n\r\n[2026-12-28 23:00:01] Equilibrado: valores do processador repostos 14 vezes neste dia\r\n\
        [2026-12-29 08:00:00] Plano: A → B · escolhido com uma tecla\r\n\
        [2026-12-29 09:00:00] Equilibrado: valores do processador repostos 2 vezes neste dia\r\n\
        [2026-12-29 09:30:00] Equilibrado 2: valores do processador repostos 7 vezes neste dia\r\n\
        [2026-12-29 10:00:00] Automação ligada\r\n";
    let (rest, count) = without_tally(old, "[2026-12-29", "Equilibrado");
    assert_eq!(count, 2);
    // Only the line of this plan and this day goes. Everything else stays.
    assert_eq!(rest.lines().count(), old.lines().count() - 1);
    assert!(rest.contains("repostos 14 vezes") && rest.contains("repostos 7 vezes"));
    assert!(rest.starts_with("\u{feff}Título") && rest.ends_with("Automação ligada\r\n"));
    assert_eq!(
        without_tally(&rest, "[2026-12-29", "Equilibrado"),
        (rest.clone(), 0)
    );
    assert_eq!(
        tally("Equilibrado", 1),
        "Equilibrado: valores do processador repostos 1 vez neste dia"
    );
    // What is written is found again.
    let line = format!("[2026-12-29 11:00:00] {}\r\n", tally("Equilibrado", 3));
    assert_eq!(
        without_tally(&line, "[2026-12-29", "Equilibrado"),
        (String::new(), 3)
    );
    assert_eq!(stamp().len(), 21);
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

#[test]
fn empty_bytes_after_a_power_loss_do_not_reach_the_next_line() {
    let dir = std::env::temp_dir().join(format!(
        "winhance-mend-{}-{}",
        std::process::id(),
        module_path!().replace("::", "-")
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("EnergyHistory.txt");
    mend(&path).unwrap();
    assert!(!path.exists(), "a missing file stays missing");
    for (broken, whole) in [
        // As on 30 December 2026: the last line is lost.
        ("a\r\nb\r\n\0\0\0\0", "a\r\nb\r\n"),
        // An older version wrote on after it.
        ("a\r\n\0\0\0[c\r\n", "a\r\n[c\r\n"),
        // Only a part of the line arrived.
        ("a\r\n[b\0\0", "a\r\n[b\r\n"),
        ("\0\0\0", ""),
        ("a\r\nb\r\n", "a\r\nb\r\n"),
    ] {
        fs::write(&path, broken).unwrap();
        mend(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), whole, "{broken:?}");
    }
    let other = dir.join("OptionsHistory.txt");
    fs::write(&other, "\u{feff}T\r\n\r\n[um\r\n\0\0").unwrap();
    append(&other, "T", "dois").unwrap();
    let text = fs::read_to_string(&other).unwrap();
    assert!(
        text.ends_with("] dois\r\n") && !text.contains('\0'),
        "{text:?}"
    );
    assert!(text.contains("[um\r\n["));
    fs::remove_dir_all(dir).unwrap();
}

fn append_change(prefs: &Preferences, before: Guid, after: Guid) -> io::Result<()> {
    let dir = known_folder(&FOLDERID_ProgramData)?.join("Winhance");
    reject_reparse_point(&dir)?;
    fs::create_dir_all(&dir)?;
    let path = dir.join("ChangeHistory.txt");
    reject_reparse_point(&path)?;
    let _turn = Turn::take();
    let _ = mend_once(&path);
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
