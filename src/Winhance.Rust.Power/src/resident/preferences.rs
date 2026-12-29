use serde_json::Value;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use winhance_power::Guid;
pub use winhance_power::storage::reject_reparse_point;
use winhance_power::storage::{read_preferences, write_json_atomic};

#[derive(Default)]
pub struct Preferences {
    pub data: Value,
    recovered: bool,
}

impl Preferences {
    pub(crate) fn using_backup(&self) -> bool {
        self.recovered
    }
    pub fn read(path: &Path) -> io::Result<Self> {
        let (bytes, recovered) = read_preferences(path)?;
        let decode = |bytes: &[u8]| -> io::Result<Value> {
            let data: Value = serde_json::from_slice(bytes)?;
            let invalid = !data.is_object()
                || ["SavedPowerValueProfilesV1", "DisplayRefreshProfilesV1"]
                    .iter()
                    .any(|key| {
                        data.get(*key)
                            .is_some_and(|v| !v.is_null() && !v.is_object())
                    });
            if invalid {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Formato inválido das preferências de energia",
                ));
            }
            Ok(data)
        };
        match decode(&bytes) {
            Ok(data) => Ok(Self { data, recovered }),
            Err(error) if !recovered => {
                let backup = path.with_extension("json.bak");
                if !backup.is_file() {
                    return Err(error);
                }
                let (saved, _) = read_preferences(&backup)?;
                Ok(Self {
                    data: decode(&saved)?,
                    recovered: true,
                })
            }
            Err(e) => Err(e),
        }
    }

    pub fn enabled(&self, key: &str) -> bool {
        match &self.data[key] {
            Value::Bool(value) => *value,
            Value::Number(number) => number.as_f64().is_none_or(|value| value != 0.0),
            Value::String(value) => {
                !matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "0")
            }
            _ => true,
        }
    }

    pub fn assigned(&self, target: Guid) -> bool {
        self.data["TrayPowerPlanGuids"]
            .as_array()
            .is_some_and(|slots| {
                slots
                    .iter()
                    .take(3)
                    .filter_map(Value::as_str)
                    .any(|value| value.parse::<Guid>() == Ok(target))
            })
    }

    pub fn by_plan(&self, key: &str, plan: Guid) -> Option<&Value> {
        self.data[key]
            .as_object()?
            .iter()
            .find_map(|(id, entry)| (id.parse::<Guid>() == Ok(plan)).then_some(entry))
    }

    pub fn remember(&self, path: &Path, plan: Guid, active: impl Fn() -> bool) -> io::Result<()> {
        if !self.assigned(plan) || self.using_backup() {
            return Err(io::Error::other(
                "Confirme os atalhos e as preferências de energia.",
            ));
        }
        let unchanged =
            || Self::read(path).is_ok_and(|p| !p.using_backup() && p.data == self.data) && active();
        if self.data["LastSelectedPowerPlanGuid"]
            .as_str()
            .and_then(|v| v.parse().ok())
            == Some(plan)
        {
            return if unchanged() {
                Ok(())
            } else {
                Err(io::Error::other(
                    "O plano ou as preferências mudaram entretanto.",
                ))
            };
        }
        let mut fresh = Self {
            data: self.data.clone(),
            recovered: false,
        };
        fresh.data["LastSelectedPowerPlanGuid"] = Value::String(plan.to_string());
        fresh.write_checked(path, unchanged)
    }

    pub fn portuguese(&self) -> bool {
        self.data["Language"]
            .as_str()
            .map_or_else(system_portuguese, |language| {
                language.to_ascii_lowercase().starts_with("pt")
            })
    }

    #[cfg(test)]
    fn write(&self, path: &Path) -> io::Result<()> {
        self.write_checked(path, || true)
    }

    pub(crate) fn write_checked(
        &self,
        path: &Path,
        guard: impl FnOnce() -> bool,
    ) -> io::Result<()> {
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing settings directory"))?;
        if let Some(parent) = directory.parent() {
            reject_reparse_point(parent)?;
        }
        reject_reparse_point(directory)?;
        fs::create_dir_all(directory)?;
        let backup = if self.using_backup() {
            temporary_name(path, "corrupt")
        } else {
            path.with_extension("json.bak")
        };
        let mut bytes = serde_json::to_vec_pretty(&self.data)?;
        bytes.push(b'\n');
        let before = (!self.using_backup())
            .then(|| fs::read(path).ok())
            .flatten();
        write_json_atomic(path, Some(&backup), &bytes, guard)?;
        // The preferences are saved. A copy that fails is no reason to say otherwise.
        if let Some(before) = before {
            let _ = keep_copy(path, &before, &crate::history::today());
        }
        Ok(())
    }
}

const COPIES: usize = 7;
fn copy_day(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_str()?;
    let day = name
        .strip_prefix("UserPreferences-")?
        .strip_suffix(".json")?;
    let digit = |(index, c): (usize, char)| match index {
        4 | 7 => c == '-',
        _ => c.is_ascii_digit(),
    };
    (day.len() == 10 && day.chars().enumerate().all(digit)).then(|| day.to_owned())
}
/// The copies of earlier days with their date, the newest first.
pub fn copies(path: &Path) -> Vec<(String, PathBuf)> {
    let folder = path.with_file_name("Copias");
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = files
        .filter_map(|file| Some((copy_day(&file.path())?, file.path())))
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
}
/// The single backup next to the preferences is replaced with every change of
/// plan. This keeps how they were before the first change of a day, for the last
/// seven days on which something else than the chosen plan was different.
fn keep_copy(path: &Path, before: &[u8], day: &str) -> io::Result<()> {
    let known = copies(path);
    if known.iter().any(|copy| copy.0 == day) {
        return Ok(());
    }
    let compare = |bytes: &[u8]| -> io::Result<Value> {
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let mut data: Value = serde_json::from_slice(text)?;
        if let Some(data) = data.as_object_mut() {
            data.remove("LastSelectedPowerPlanGuid");
        }
        Ok(data)
    };
    let new = compare(before)?;
    if let Some((_, file)) = known.first()
        && fs::read(file)
            .and_then(|bytes| compare(&bytes))
            .is_ok_and(|old| old == new)
    {
        return Ok(());
    }
    let folder = path.with_file_name("Copias");
    reject_reparse_point(&folder)?;
    fs::create_dir_all(&folder)?;
    let file = folder.join(format!("UserPreferences-{day}.json"));
    write_json_atomic(&file, None, before, || true)?;
    for (_, old) in copies(path).into_iter().skip(COPIES) {
        reject_reparse_point(&old)?;
        fs::remove_file(old)?;
    }
    Ok(())
}

fn system_portuguese() -> bool {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    (unsafe { GetUserDefaultUILanguage() } & 0x03ff) == 0x16
}

fn temporary_name(path: &Path, kind: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    path.with_extension(format!(
        "json.{kind}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let path = temporary_name(
            &std::env::temp_dir().join("Winhance-Rust-Phase3-fixture"),
            "test",
        );
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn invalid_profile_container_recovers_and_preserves_backup() {
        let dir = fixture();
        let path = dir.join("UserPreferences.json");
        let backup = path.with_extension("json.bak");
        let valid = br#"{"Extra":42}"#;
        fs::write(&backup, valid).unwrap();
        fs::write(&path, br#"{"SavedPowerValueProfilesV1":[]}"#).unwrap();
        let p = Preferences::read(&path).unwrap();
        assert!(p.using_backup());
        assert_eq!(p.data["Extra"], 42);
        p.write(&path).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), valid);
        assert!(!Preferences::read(&path).unwrap().using_backup());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remembers_selection_without_discarding_existing_preferences_or_backup() {
        let root = fixture();
        let path = root.join("UserPreferences.json");
        let plan = "381b4222-f694-41f0-9685-ff5bb260df2e";
        let old_json = format!(
            r#"{{"TrayPowerPlanGuids":["{plan}"],"OtherSettings":{{"number":123456789012345678901234.56789}}}}"#
        );
        fs::write(&path, &old_json).unwrap();
        Preferences::read(&path)
            .unwrap()
            .remember(&path, plan.parse().unwrap(), || true)
            .unwrap();

        let updated = Preferences::read(&path).unwrap().data;
        assert_eq!(updated["LastSelectedPowerPlanGuid"], plan);
        assert_eq!(
            updated["OtherSettings"]["number"].to_string(),
            "123456789012345678901234.56789"
        );
        let backup = path.with_extension("json.bak");
        assert_eq!(fs::read_to_string(&backup).unwrap(), old_json);
        assert_eq!(fs::read_to_string(&copies(&path)[0].1).unwrap(), old_json);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_to_replace_another_edit_or_remember_a_stale_plan() {
        let root = fixture();
        let path = root.join("UserPreferences.json");
        let plan: Guid = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
        let first = serde_json::json!({"TrayPowerPlanGuids":[plan.to_string()]}).to_string();
        fs::write(&path, &first).unwrap();
        let prefs = Preferences::read(&path).unwrap();
        assert!(prefs.remember(&path, plan, || false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), first);
        let newer = r#"{"OtherSettings":123}"#;
        fs::write(&path, newer).unwrap();
        assert!(prefs.remember(&path, plan, || true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_to_overwrite_unrecoverable_preferences() {
        let root = fixture();
        let path = root.join("UserPreferences.json");
        fs::write(&path, "{broken").unwrap();
        let plan = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
        assert!(
            Preferences::read(&path)
                .and_then(|p| p.remember(&path, plan, || true))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn copies_keep_the_last_seven_days_with_changes() {
        let root = fixture();
        let path = root.join("UserPreferences.json");
        let state = |profile: u32, plan: &str| {
            serde_json::json!({"Profile": profile, "LastSelectedPowerPlanGuid": plan})
                .to_string()
                .into_bytes()
        };
        let days = || {
            copies(&path)
                .into_iter()
                .map(|copy| copy.0)
                .collect::<Vec<_>>()
        };
        keep_copy(&path, &state(1, "a"), "2026-12-01").unwrap();
        // The second change of a day keeps how the day began.
        keep_copy(&path, &state(2, "a"), "2026-12-01").unwrap();
        assert_eq!(fs::read(&copies(&path)[0].1).unwrap(), state(1, "a"));
        // Another plan alone is not worth a copy, however many days it goes on.
        for day in 2..=9 {
            keep_copy(&path, &state(1, "b"), &format!("2026-12-0{day}")).unwrap();
        }
        assert_eq!(days(), ["2026-12-01"]);
        let other = root.join("Copias").join("notas.json");
        fs::write(&other, "{}").unwrap();
        for day in 10..=18 {
            keep_copy(&path, &state(day, "a"), &format!("2026-12-{day}")).unwrap();
        }
        assert_eq!(days().len(), COPIES);
        assert_eq!(
            (days()[0].as_str(), days()[6].as_str()),
            ("2026-12-18", "2026-12-12")
        );
        assert!(other.is_file(), "only its own copies are removed");
        // Something that cannot be read as preferences is not a copy.
        assert!(keep_copy(&path, b"{broken", "2026-12-19").is_err());
        assert_eq!(days()[0], "2026-12-18");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_makes_the_copy_of_the_day() {
        let root = fixture();
        let path = root.join("UserPreferences.json");
        fs::write(&path, br#"{"Profile":1}"#).unwrap();
        let mut prefs = Preferences::read(&path).unwrap();
        prefs.data["Profile"] = 2.into();
        assert!(prefs.write_checked(&path, || false).is_err());
        assert!(copies(&path).is_empty(), "nothing was saved");
        prefs.write(&path).unwrap();
        prefs.data["Profile"] = 3.into();
        prefs.write(&path).unwrap();
        let found = copies(&path);
        assert_eq!(
            (found.len(), found[0].0.clone()),
            (1, crate::history::today())
        );
        assert_eq!(fs::read(&found[0].1).unwrap(), br#"{"Profile":1}"#);
        fs::remove_dir_all(root).unwrap();
    }
}
