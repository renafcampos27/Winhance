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
        return Err("O perfil de energia guardado não é válido.".into());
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
        Err("O plano ativo mudou durante a aplicação.".into())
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
    apply_checked(io, scheme, entries, pt, false, || Ok(()))
}

// Keep the original values until both Windows and the preferences file agree.
// The optional retry is for a plan activation only. It never retries a file save.
fn apply_checked(
    io: &mut impl PowerIo,
    scheme: Guid,
    entries: &[Entry],
    pt: bool,
    retry_write: bool,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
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
    let mut may_retry = retry_write;
    let result = (|| {
        for &(entry, old) in &previous {
            if old == entry.value {
                continue;
            }
            require_active(io, scheme)?;
            // A provider can return an error after making the write.
            attempted.push((entry, old));
            if let Err(first) = io.write(scheme, entry.key, entry.value) {
                let failed = |code| format!("{} · falha ao escrever (Windows {code}).", entry.name);
                if !may_retry {
                    return Err(failed(first));
                }
                may_retry = false;
                // The driver can report failure after changing the value.
                require_active(io, scheme)?;
                if read_back(io, scheme, entry)? != entry.value {
                    require_active(io, scheme)?;
                    io.write(scheme, entry.key, entry.value).map_err(failed)?;
                }
            }
        }
        if attempted.is_empty() {
            require_active(io, scheme)?;
            return save();
        }
        // Confirm the applied plan. Reading between the write and activation
        // can still report the old value.
        activate_values(io, scheme)?;
        // Retry only confirmed resets of a saved zero. A plan selection allows
        // one additional activation after two resets. Ordinary edits keep their bound.
        let retries = if retry_write { 2 } else { 1 };
        for round in 0..=retries {
            let mut retry = Vec::new();
            for &(entry, old) in &previous {
                let actual = read_back(io, scheme, entry)?;
                if actual == entry.value {
                    continue;
                }
                if !entry.retry_cpu_zero || entry.value != 0 || round == retries {
                    return Err(mismatch(entry, entry.value, actual, pt));
                }
                crate::history::record(&format!(
                    "Plano {scheme} · {} ({}) · Windows {actual}, guardado 0 · repetição {}/{}",
                    entry.name,
                    if entry.key.ac { "AC" } else { "DC" },
                    round + 1,
                    retries
                ));
                retry.push((entry, old));
            }
            if retry.is_empty() {
                break;
            }
            for (entry, old) in retry {
                require_active(io, scheme)?;
                if !attempted
                    .iter()
                    .any(|(changed, _)| changed.key == entry.key)
                {
                    attempted.push((entry, old));
                }
                io.write(scheme, entry.key, 0).map_err(|code| {
                    format!("{} · falha ao repor o mínimo (Windows {code}).", entry.name)
                })?;
            }
            activate_values(io, scheme)?;
        }
        require_active(io, scheme)?;
        save()
    })();

    if let Err(error) = result {
        let mut rollback_ok = true;
        // A provider can defer the write until activation. An unchanged read
        // does not prove that there is no pending value to undo.
        for &(entry, old) in attempted.iter().rev() {
            let _ = io.write(scheme, entry.key, old);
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

#[allow(dead_code)]
enum Selection {
    Shortcut,
    Window { expected: Guid, force: bool },
    Automatic,
    Logon,
}

fn profile_entries(scheme: Guid, prefs: &Preferences, force: bool) -> Result<Vec<Entry>, String> {
    if !force && (!prefs.enabled("ReapplySavedPowerValues") || prefs.using_backup()) {
        return Ok(Vec::new());
    }
    let Some(profile) = prefs.by_plan("SavedPowerValueProfilesV1", scheme) else {
        return if force {
            Err("Perfil indisponível".into())
        } else {
            Ok(Vec::new())
        };
    };
    let snapshot = Snapshot::deserialize(profile).map_err(|error| error.to_string())?;
    let mut entries = validate(snapshot, scheme)?;
    let battery = has_battery();
    entries.retain(|entry| entry.key.ac || battery);
    if force && entries.is_empty() {
        return Err("Sem valores aplicáveis".into());
    }
    Ok(entries)
}

/// Windows sets the brightness but keeps one level for each plan, so a change of
/// plan also moved the screen. This gives `to` the level of `from`, for charger
/// and battery apart. Without a level to read there is nothing to share.
fn share_brightness(io: &mut impl PowerIo, from: Guid, to: Guid) {
    let id = |text: &str| text.parse::<Guid>().expect("a fixed identifier");
    let subgroup = id("7516b95f-f776-4464-8c53-06167f40cc99");
    let setting = id("aded5e82-b909-4619-9949-f5d71dac0bcb");
    for ac in [true, false] {
        let key = Key {
            subgroup,
            setting,
            ac,
        };
        if let (Ok(level), Ok(old)) = (io.read(from, key), io.read(to, key))
            && level <= 100
            && level != old
        {
            let _ = io.write(to, key, level);
        }
    }
}

/// Gives every plan the brightness that is set in Windows now.
pub fn same_brightness() {
    let Ok(active) = active_scheme() else { return };
    let mut plans = Vec::new();
    visit_plans(|plan, _, _| {
        plans.push(*plan);
        true
    });
    for plan in plans.into_iter().filter(|plan| *plan != active) {
        share_brightness(&mut WindowsPower, active, plan);
    }
}

/// What kind of plan this is, as Windows sees it: 0 saves power, 1 is for
/// performance and 2 is balanced. Copies with another name keep their kind.
pub fn personality(plan: Guid) -> Option<u32> {
    let subgroup = "fea3413e-7e05-4911-9a71-700331f1c294".parse().ok()?;
    let setting = "245d8541-3943-4422-b025-13a784f679b7".parse().ok()?;
    winhance_power::values::read(plan, subgroup, setting, true).ok()
}

fn activate_checked(
    io: &mut impl PowerIo,
    before: Guid,
    plan: Guid,
    entries: &[Entry],
    pt: bool,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    require_active(io, before)?;
    let result = (|| {
        if before != plan {
            // Before the change, so the screen never flashes.
            share_brightness(io, before, plan);
            io.activate(plan)
                .map_err(|code| format!("Falha ao ativar o plano (Windows {code})."))?;
        }
        require_active(io, plan)?;
        apply_checked(io, plan, entries, pt, true, save)
    })();
    if let Err(error) = result {
        if before == plan {
            return Err(error);
        }
        // Never undo a third party's later plan selection.
        match io.active() {
            Ok(id) if id == plan => {
                let _ = io.activate(before);
                if io.active() == Ok(before) {
                    return Err(format!("{error} Plano anterior reposto."));
                }
                return Err(format!(
                    "{error} Não foi possível confirmar a reposição do plano anterior."
                ));
            }
            Ok(id) if id != before => {
                return Err(format!("{error} Outro plano foi ativado entretanto."));
            }
            Err(_) => return Err(format!("{error} Não foi possível confirmar o plano ativo.")),
            _ => return Err(error),
        }
    }
    Ok(())
}

// The caller holds the shared energy edit lock throughout this operation.
fn activate_installed(
    path: &Path,
    plan: Guid,
    prefs: &Preferences,
    selection: Selection,
    cause: &str,
) -> Result<bool, String> {
    let assigned = prefs.assigned(plan);
    if matches!(selection, Selection::Shortcut | Selection::Logon) && !assigned {
        return Err("O plano deste atalho já não está instalado.".into());
    }
    if !installed(plan)? {
        return Err("Plano indisponível".into());
    }
    let remember = assigned && matches!(selection, Selection::Shortcut | Selection::Window { .. });
    let force = matches!(selection, Selection::Window { force: true, .. });
    let mut io = WindowsPower;
    let before = match selection {
        Selection::Window { expected, .. } => expected,
        _ => io
            .active()
            .map_err(|e| format!("Não foi possível ler o plano atual (Windows {e})."))?,
    };
    let entries = profile_entries(plan, prefs, force)?;
    activate_checked(&mut io, before, plan, &entries, prefs.portuguese(), || {
        if remember {
            prefs
                .remember(path, plan, || WindowsPower.active() == Ok(plan))
                .map_err(|e| format!("Não foi possível guardar o plano escolhido. {e}"))?;
        }
        Ok(())
    })?;
    if before != plan {
        crate::history::plan_changed(prefs, before, plan, cause);
    }
    Ok(remember)
}

pub fn select(path: &Path, plan: &str, cause: &str) -> Result<(), String> {
    let _guard = lock_edits()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    activate_installed(path, plan.parse()?, &prefs, Selection::Shortcut, cause).map(|_| ())
}

pub fn automate(path: &Path, plan: &str, cause: &str) -> Result<(), String> {
    let _guard = lock_edits()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    activate_installed(path, plan.parse()?, &prefs, Selection::Automatic, cause).map(|_| ())
}

pub fn logon(path: &Path) -> Result<(), String> {
    let _guard = lock_edits()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    if prefs.using_backup() {
        return Err(
            "Preferências recuperadas da cópia local. Confirme-as antes de repor o plano.".into(),
        );
    }
    if prefs.enabled("RestorePowerPlanOnLogon")
        && let Some(value) = prefs.data["LastSelectedPowerPlanGuid"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
    {
        return activate_installed(
            path,
            value.parse()?,
            &prefs,
            Selection::Logon,
            "início de sessão",
        )
        .map(|_| ());
    }
    let mut io = WindowsPower;
    let current = io.active().map_err(|e| format!("Windows {e}"))?;
    let entries = profile_entries(current, &prefs, false)?;
    apply_checked(&mut io, current, &entries, prefs.portuguese(), true, || {
        Ok(())
    })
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
        fn activate(&mut self, plan: Guid) -> Result<(), u32> {
            self.active = plan;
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
    fn selection_survives_two_resets_but_stops_after_three() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        for n in 0..=3 {
            let mut io = fake(entries[0].key);
            io.reset_cpu_zero = n;
            let mut saved = 0;
            let r = activate_checked(&mut io, scheme(), scheme(), &entries, true, || {
                saved += 1;
                Ok(())
            });
            assert_eq!(r.is_ok(), n < 3);
            assert_eq!(saved, usize::from(n < 3));
            assert_eq!(io.values[&entries[0].key], if n < 3 { 0 } else { 5 });
            assert_eq!(io.writes.len(), n + 1);
        }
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
    fn failed_save_restores_previous_plan_and_deferred_writes() {
        let entries = validate(snapshot(0), scheme()).unwrap();
        let mut io = fake(entries[0].key);
        let before = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".parse().unwrap();
        io.active = before;
        io.pending = Some(HashMap::new());
        let error = activate_checked(&mut io, before, scheme(), &entries, true, || {
            Err("save blocked".into())
        })
        .unwrap_err();
        assert!(error.contains("save blocked"));
        assert_eq!(io.active, before);
        assert_eq!(io.writes, [0, 5]);
        assert!(io.pending.unwrap().is_empty());
        assert_eq!(io.values[&entries[0].key], 5);
    }

    #[test]
    fn invalid_ranges_and_setting_identity_are_rejected() {
        assert!(validate(snapshot(101), scheme()).is_err());
        let mut profile = snapshot(10);
        profile.values[0].setting_id = "processor-max-state".into();
        assert!(validate(profile, scheme()).is_err());
    }

    /// One value per plan, as in Windows.
    struct Plans {
        active: Guid,
        values: HashMap<(String, Key), u32>,
        steps: Vec<String>,
    }
    impl PowerIo for Plans {
        fn active(&self) -> Result<Guid, u32> {
            Ok(self.active)
        }
        fn read(&self, plan: Guid, key: Key) -> Result<u32, u32> {
            self.values.get(&(plan.to_string(), key)).copied().ok_or(2)
        }
        fn write(&mut self, plan: Guid, key: Key, value: u32) -> Result<(), u32> {
            self.steps.push(format!("write {value}"));
            self.values.insert((plan.to_string(), key), value);
            Ok(())
        }
        fn activate(&mut self, plan: Guid) -> Result<(), u32> {
            self.steps.push("activate".into());
            self.active = plan;
            Ok(())
        }
    }

    #[test]
    fn the_brightness_in_use_goes_along_to_the_next_plan_before_it_starts() {
        let key = |ac| Key {
            subgroup: "7516b95f-f776-4464-8c53-06167f40cc99".parse().unwrap(),
            setting: "aded5e82-b909-4619-9949-f5d71dac0bcb".parse().unwrap(),
            ac,
        };
        let (from, to) = (
            "9aee83ba-3a57-4b4c-840a-e0267f1c4a86".parse().unwrap(),
            "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap(),
        );
        let plans = |levels: [Option<u32>; 4]| Plans {
            active: from,
            values: [(from, true), (from, false), (to, true), (to, false)]
                .into_iter()
                .zip(levels)
                .filter_map(|((plan, ac), level)| Some(((plan.to_string(), key(ac)), level?)))
                .collect(),
            steps: Vec::new(),
        };
        let change = |mut io: Plans| {
            activate_checked(&mut io, from, to, &[], true, || Ok(())).unwrap();
            assert_eq!(io.active, to);
            let level = |plan, ac| io.read(plan, key(ac)).ok();
            let end = [level(to, true), level(to, false)];
            // The plan left behind is never written.
            assert_eq!(level(from, true).is_some(), level(from, false).is_some());
            (end, io.steps.join(", "))
        };
        // Charger and battery each keep their own level.
        let (end, steps) = change(plans([Some(80), Some(35), Some(22), Some(22)]));
        assert_eq!(end, [Some(80), Some(35)]);
        assert_eq!(steps, "write 80, write 35, activate");
        // The same level needs no writing.
        let (_, steps) = change(plans([Some(50); 4]));
        assert_eq!(steps, "activate");
        // A PC without a screen of its own, or a level that makes no sense.
        let (end, steps) = change(plans([None; 4]));
        assert_eq!((end, steps.as_str()), ([None, None], "activate"));
        let (end, _) = change(plans([Some(900), Some(900), Some(22), Some(22)]));
        assert_eq!(end, [Some(22), Some(22)]);
    }
}
