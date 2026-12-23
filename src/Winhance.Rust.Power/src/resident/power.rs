use crate::preferences::Preferences;
use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;
use windows_sys::Win32::System::Power::*;
use winhance_power::{Guid, active_scheme, visit_plans};

#[derive(Deserialize)]
struct Rule {
    id: String,
    subgroup: String,
    setting: String,
    ac: bool,
    dc: bool,
    min: u64,
    max: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Snapshot {
    version: u32,
    plan_guid: String,
    values: Vec<SavedValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SavedValue {
    setting_id: String,
    name: String,
    subgroup: String,
    setting: String,
    ac: bool,
    value: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    subgroup: Guid,
    setting: Guid,
    ac: bool,
}

struct Entry {
    key: Key,
    value: u32,
    name: String,
    retry_cpu_zero: bool,
}

fn validate(profile: Snapshot, scheme: Guid) -> Result<Vec<Entry>, String> {
    if profile.version != 1 || profile.plan_guid.parse() != Ok(scheme) || profile.values.is_empty()
    {
        return Err("Invalid saved power profile.".into());
    }
    let rules = rules()?;
    let mut keys = HashSet::new();
    profile
        .values
        .into_iter()
        .map(|saved| {
            let key = Key {
                subgroup: saved.subgroup.parse()?,
                setting: saved.setting.parse()?,
                ac: saved.ac,
            };
            let value = u64::from(saved.value);
            let supported = rules.iter().any(|rule| {
                rule.id == saved.setting_id
                    && rule.subgroup.parse() == Ok(key.subgroup)
                    && rule.setting.parse() == Ok(key.setting)
                    && (if key.ac { rule.ac } else { rule.dc })
                    && (rule.min..=rule.max).contains(&value)
            });
            if !supported || !keys.insert(key) {
                return Err(format!(
                    "{}: unsupported, out-of-range or duplicate power value.",
                    saved.name
                ));
            }
            Ok(Entry {
                key,
                value: saved.value,
                name: saved.name,
                retry_cpu_zero: is_retryable_cpu_minimum(&saved.setting_id),
            })
        })
        .collect()
}

fn is_retryable_cpu_minimum(setting_id: &str) -> bool {
    matches!(
        setting_id,
        "processor-min-state" | "processor-core-parking-min-cores"
    )
}

fn rules() -> Result<&'static [Rule], String> {
    static RULES: OnceLock<Result<Vec<Rule>, serde_json::Error>> = OnceLock::new();
    RULES
        .get_or_init(|| serde_json::from_str(include_str!("power-policy.json")))
        .as_ref()
        .map(Vec::as_slice)
        .map_err(|error| error.to_string())
}

fn has_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    (unsafe { GetSystemPowerStatus(&mut status) != 0 })
        && status.BatteryFlag != 255
        && status.BatteryFlag & 128 == 0
}

include!("integrity.rs");
trait PowerIo {
    fn active(&self) -> Result<Guid, u32>;
    fn read(&self, scheme: Guid, key: Key) -> Result<u32, u32>;
    fn write(&mut self, scheme: Guid, key: Key, value: u32) -> Result<(), u32>;
    fn activate(&mut self, scheme: Guid) -> Result<(), u32>;
}

struct WindowsPower;

impl PowerIo for WindowsPower {
    fn active(&self) -> Result<Guid, u32> {
        active_scheme()
    }

    fn read(&self, scheme: Guid, key: Key) -> Result<u32, u32> {
        winhance_power::values::read(scheme, key.subgroup, key.setting, key.ac)
    }

    fn write(&mut self, scheme: Guid, key: Key, value: u32) -> Result<(), u32> {
        win32(winhance_power::values::write(
            scheme,
            key.subgroup,
            key.setting,
            key.ac,
            value,
        ))
    }

    fn activate(&mut self, scheme: Guid) -> Result<(), u32> {
        win32(winhance_power::values::activate(scheme))
    }
}

fn win32(code: u32) -> Result<(), u32> {
    if code == 0 { Ok(()) } else { Err(code) }
}

fn require_active(io: &impl PowerIo, expected: Guid) -> Result<(), String> {
    let current = io
        .active()
        .map_err(|code| format!("Cannot read the active plan (Windows {code})."))?;
    if current == expected {
        Ok(())
    } else {
        Err("The active plan changed during application.".into())
    }
}

fn read_back(io: &impl PowerIo, scheme: Guid, entry: &Entry) -> Result<u32, String> {
    io.read(scheme, entry.key).map_err(|code| {
        format!(
            "{}: could not read back the value (Windows {code}).",
            entry.name
        )
    })
}

fn mismatch(entry: &Entry, expected: u32, actual: u32, pt: bool) -> String {
    if !entry.retry_cpu_zero {
        return format!(
            "{}: Windows returned {actual} instead of {expected}.",
            entry.name
        );
    }
    let source = if entry.key.ac { "AC" } else { "DC" };
    if pt {
        format!(
            "{} ({source}): pediste {expected}%, o Windows devolveu {actual}%.",
            entry.name
        )
    } else {
        format!(
            "{} ({source}): requested {expected}%, Windows returned {actual}%.",
            entry.name
        )
    }
}

fn activate_values(io: &mut impl PowerIo, scheme: Guid) -> Result<(), String> {
    require_active(io, scheme)?;
    io.activate(scheme)
        .map_err(|code| format!("Cannot apply saved power values (Windows {code})."))?;
    require_active(io, scheme)
}

fn apply(io: &mut impl PowerIo, scheme: Guid, entries: &[Entry], pt: bool) -> Result<(), String> {
    if entries.is_empty() {
        return Ok(());
    }
    let previous: Vec<_> = entries
        .iter()
        .map(|entry| {
            require_active(io, scheme)?;
            io.read(scheme, entry.key)
                .map(|value| (entry, value))
                .map_err(|code| {
                    format!(
                        "{}: could not read the previous value (Windows {code}).",
                        entry.name
                    )
                })
        })
        .collect::<Result<_, _>>()?;
    let mut attempted = Vec::new();
    let result = (|| {
        for &(entry, old) in &previous {
            if old == entry.value {
                continue;
            }
            require_active(io, scheme)?;
            // A provider can return an error after making the write.
            attempted.push((entry, old));
            io.write(scheme, entry.key, entry.value)
                .map_err(|code| format!("{}: could not write (Windows {code}).", entry.name))?;
        }
        if attempted.is_empty() {
            return require_active(io, scheme);
        }
        // Confirm the applied plan. Reading between the write and activation
        // can still report the old value.
        activate_values(io, scheme)?;
        let mut retry = Vec::new();
        for &(entry, old) in &previous {
            let actual = read_back(io, scheme, entry)?;
            if actual != entry.value {
                if entry.retry_cpu_zero && entry.value == 0 {
                    retry.push((entry, old));
                } else {
                    return Err(mismatch(entry, entry.value, actual, pt));
                }
            }
        }
        if !retry.is_empty() {
            // Retry jointly so both AC/DC values get the same activation.
            for (entry, old) in retry {
                require_active(io, scheme)?;
                if !attempted
                    .iter()
                    .any(|(changed, _)| changed.key == entry.key)
                {
                    attempted.push((entry, old));
                }
                io.write(scheme, entry.key, 0).map_err(|code| {
                    format!(
                        "{}: could not retry the minimum (Windows {code}).",
                        entry.name
                    )
                })?;
            }
            activate_values(io, scheme)?;
            for entry in entries {
                let actual = read_back(io, scheme, entry)?;
                if actual != entry.value {
                    return Err(mismatch(entry, entry.value, actual, pt));
                }
            }
        }
        require_active(io, scheme)
    })();

    if let Err(error) = result {
        let mut rollback_ok = true;
        for &(entry, old) in attempted.iter().rev() {
            rollback_ok &= io.write(scheme, entry.key, old).is_ok();
        }
        if !attempted.is_empty() && io.active() == Ok(scheme) {
            rollback_ok &= io.activate(scheme).is_ok();
        }
        for (entry, old) in attempted {
            rollback_ok &= io.read(scheme, entry.key) == Ok(old);
        }
        return if rollback_ok {
            Err(error)
        } else if pt {
            Err(format!(
                "{error} Não foi possível confirmar a reposição dos valores anteriores."
            ))
        } else {
            Err(format!("{error} Rollback could not be confirmed."))
        };
    }
    Ok(())
}

pub(crate) fn installed(scheme: Guid) -> Result<bool, String> {
    let mut found = false;
    let status = visit_plans(|id, _, _| {
        found |= *id == scheme;
        true
    });
    win32(status).map_err(|code| format!("Cannot list installed plans (Windows {code})."))?;
    Ok(found)
}

fn switch_to(
    io: &mut WindowsPower,
    scheme: Guid,
    prefs: &Preferences,
    cause: &str,
) -> Result<(), String> {
    if !prefs.assigned(scheme) {
        return Err("The selected shortcut is no longer an installed power plan.".into());
    }
    activate_installed(io, scheme, prefs, cause)
}

fn activate_installed(
    io: &mut WindowsPower,
    scheme: Guid,
    prefs: &Preferences,
    cause: &str,
) -> Result<(), String> {
    if !installed(scheme)? {
        return Err("The selected shortcut is no longer an installed power plan.".into());
    }
    let active = io
        .active()
        .map_err(|code| format!("Cannot read the active plan (Windows {code})."))?;
    if active != scheme {
        io.activate(scheme)
            .map_err(|code| format!("Cannot activate the plan (Windows {code})."))?;
    }
    require_active(io, scheme)?;
    if active != scheme {
        crate::history::plan_changed(prefs, active, scheme, cause);
    }
    Ok(())
}

fn apply_profile(io: &mut WindowsPower, scheme: Guid, prefs: &Preferences) -> Result<(), String> {
    let entries = profile_entries(io, scheme, prefs)?;
    apply(io, scheme, &entries, prefs.portuguese())
}

fn profile_entries(
    io: &WindowsPower,
    scheme: Guid,
    prefs: &Preferences,
) -> Result<Vec<Entry>, String> {
    if !prefs.enabled("ReapplySavedPowerValues") {
        return Ok(Vec::new());
    }
    let Some(profile) = prefs.by_plan("SavedPowerValueProfilesV1", scheme) else {
        return Ok(Vec::new());
    };
    require_active(io, scheme)?;
    if !installed(scheme)? {
        return Err("The active plan is no longer installed.".into());
    }
    let snapshot = Snapshot::deserialize(profile).map_err(|error| error.to_string())?;
    let mut entries = validate(snapshot, scheme)?;
    let battery = has_battery();
    entries.retain(|entry| entry.key.ac || battery);
    Ok(entries)
}

pub fn select(path: &Path, plan: &str) -> Result<(), String> {
    let _guard = lock_edits()?;
    let scheme = plan.parse()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    let mut io = WindowsPower;
    switch_to(&mut io, scheme, &prefs, "escolhido no ícone")?;
    let remember = require_active(&io, scheme).and_then(|()| {
        Preferences::remember(path, scheme)
            .map_err(|error| format!("Cannot save the last plan: {error}"))
    });
    apply_profile(&mut io, scheme, &prefs)?;
    remember
}

/// Automatic changes leave LastSelectedPowerPlanGuid alone, so sign-in still
/// restores the plan chosen by the user.
pub fn automate(path: &Path, plan: &str, cause: &str) -> Result<(), String> {
    let _guard = lock_edits()?;
    let scheme = plan.parse()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    let mut io = WindowsPower;
    activate_installed(&mut io, scheme, &prefs, cause)?;
    apply_profile(&mut io, scheme, &prefs)
}

pub fn logon(path: &Path) -> Result<(), String> {
    let _guard = lock_edits()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    let mut io = WindowsPower;
    let restore = if prefs.enabled("RestorePowerPlanOnLogon") {
        match prefs.data["LastSelectedPowerPlanGuid"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
        {
            Some(value) => value
                .parse()
                .map_err(String::from)
                .and_then(|scheme| switch_to(&mut io, scheme, &prefs, "início de sessão")),
            None => Ok(()),
        }
    } else {
        Ok(())
    };
    let current = io
        .active()
        .map_err(|code| format!("Cannot read the active plan (Windows {code})."))?;
    apply_profile(&mut io, current, &prefs)?;
    restore
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn scheme() -> Guid {
        "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap()
    }

    fn snapshot(value: u32) -> Snapshot {
        Snapshot {
            version: 1,
            plan_guid: scheme().to_string(),
            values: vec![SavedValue {
                setting_id: "processor-min-state".into(),
                name: "CPU minimum".into(),
                subgroup: "54533251-82be-4824-96c1-47b60b740d00".into(),
                setting: "893dee8e-2bef-41e0-89c6-b55d0929964c".into(),
                ac: true,
                value,
            }],
        }
    }

    struct FakePower {
        active: Guid,
        values: HashMap<Key, u32>,
        writes: Vec<u32>,
        fail_once: bool,
        activations: usize,
        pending: Option<HashMap<Key, u32>>,
        reset_cpu_zero: usize,
    }

    impl PowerIo for FakePower {
        fn active(&self) -> Result<Guid, u32> {
            Ok(self.active)
        }
        fn read(&self, _: Guid, key: Key) -> Result<u32, u32> {
            self.values.get(&key).copied().ok_or(2)
        }
        fn write(&mut self, _: Guid, key: Key, value: u32) -> Result<(), u32> {
            self.writes.push(value);
            if let Some(pending) = &mut self.pending {
                pending.insert(key, value);
            } else {
                self.values.insert(key, value);
            }
            if std::mem::take(&mut self.fail_once) {
                Err(5)
            } else {
                Ok(())
            }
        }
        fn activate(&mut self, _: Guid) -> Result<(), u32> {
            self.activations += 1;
            if let Some(pending) = &mut self.pending {
                self.values.extend(pending.drain());
            }
            if self.reset_cpu_zero > 0 {
                self.reset_cpu_zero -= 1;
                for value in self.values.values_mut() {
                    if *value == 0 {
                        *value = 5;
                    }
                }
            }
            Ok(())
        }
    }

    fn fake(key: Key) -> FakePower {
        FakePower {
            active: scheme(),
            values: HashMap::from([(key, 5)]),
            writes: Vec::new(),
            fail_once: false,
            activations: 0,
            pending: None,
            reset_cpu_zero: 0,
        }
    }

    #[test]
    fn zero_is_confirmed_after_activation_when_the_first_read_would_still_show_five() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        io.pending = Some(HashMap::new());
        assert_eq!(apply(&mut io, scheme(), &entries, false), Ok(()));
        assert_eq!(io.writes, [0]);
        assert_eq!(io.values[&entries[0].key], 0);
        assert_eq!(io.activations, 1);
    }

    #[test]
    fn zero_is_retried_once_if_the_first_activation_returns_five() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        io.reset_cpu_zero = 1;
        assert_eq!(apply(&mut io, scheme(), &entries, false), Ok(()));
        assert_eq!(io.writes, [0, 0]);
        assert_eq!(io.values[&entries[0].key], 0);
        assert_eq!(io.activations, 2);
    }

    #[test]
    fn repeated_mismatch_reports_requested_and_actual_and_stops() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        io.reset_cpu_zero = 2;
        let error = apply(&mut io, scheme(), &entries, false).unwrap_err();
        assert!(error.contains("0%") && error.contains("5%"));
        assert_eq!(io.writes, [0, 0, 5]);
        assert_eq!(io.values[&entries[0].key], 5);
        assert_eq!(io.activations, 3);
    }

    #[test]
    fn saved_zero_is_written_activated_and_verified() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        assert!(apply(&mut io, scheme(), &entries, false).is_ok());
        assert_eq!(io.writes, [0]);
        assert_eq!(io.values[&entries[0].key], 0);
        assert_eq!(io.activations, 1);
    }

    #[test]
    fn failure_after_partial_write_restores_original_value() {
        let entries = validate(snapshot(10), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        io.fail_once = true;
        assert!(apply(&mut io, scheme(), &entries, false).is_err());
        assert_eq!(io.writes, [10, 5]);
        assert_eq!(io.values[&entries[0].key], 5);
    }

    #[test]
    fn no_write_if_the_requested_plan_is_no_longer_active() {
        let entries = validate(snapshot(10), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        io.active = Guid::default();
        assert!(apply(&mut io, scheme(), &entries, false).is_err());
        assert!(io.writes.is_empty());
        assert_eq!(io.activations, 0);
    }

    #[test]
    fn invalid_ranges_and_setting_identity_are_rejected() {
        assert!(validate(snapshot(101), scheme()).is_err());
        let mut profile = snapshot(10);
        profile.values[0].setting_id = "processor-max-state".into();
        assert!(validate(profile, scheme()).is_err());
    }
}
