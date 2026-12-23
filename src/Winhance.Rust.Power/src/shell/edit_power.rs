use crate::editor::{Edit, Setting};
use serde_json::json;

fn durations(ac: Option<u32>, dc: Option<u32>) -> Vec<(u32, String)> {
    let mut values: Vec<_> = [
        0, 1, 2, 3, 5, 10, 15, 20, 25, 30, 45, 60, 90, 120, 180, 240, 300, 360,
    ]
    .into_iter()
    .map(|m| m * 60)
    .chain(ac)
    .chain(dc)
    .collect();
    values.sort_unstable();
    values.dedup();
    values
        .into_iter()
        .map(|n| {
            (
                n,
                match n {
                    0 => "Nunca".into(),
                    n if n % 60 == 0 => format!("{} min", n / 60),
                    n => format!("{n} s"),
                },
            )
        })
        .collect()
}
#[test]
fn timers_preserve_nonstandard_seconds() {
    let list = durations(Some(61), Some(600));
    assert_eq!(list[0], (0, "Nunca".into()));
    assert!(list.contains(&(61, "61 s".into())));
    assert_eq!(list.iter().filter(|e| e.0 == 600).count(), 1);
}

fn field(id: &str) -> Result<&'static Rule, String> {
    rules()?
        .iter()
        .find(|r| r.id == id)
        .ok_or("Definição desconhecida".into())
}
fn mode(key: Key, n: u32) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let code = unsafe {
        PowerReadPossibleFriendlyName(
            std::ptr::null_mut(),
            &key.subgroup.windows(),
            &key.setting.windows(),
            n,
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if code != 0 {
        return None;
    }
    let text =
        String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())]);
    (!text.is_empty()).then_some(text)
}
/// Every option of the original list, plus a current value it does not know.
fn modes(entry: &crate::catalog::Entry, ac: Option<u32>, dc: Option<u32>) -> Vec<(u32, String)> {
    if entry.unit == "Minutes" {
        return durations(ac, dc);
    }
    let mut list = entry.options.clone();
    if list.is_empty() {
        return list;
    }
    let seconds = entry.id.ends_with("-timeout");
    for value in [ac, dc].into_iter().flatten() {
        if !list.iter().any(|mode| mode.0 == value) {
            let name = match value {
                n if seconds && n % 60 == 0 => format!("{} min", n / 60),
                n if seconds => format!("{n} s"),
                n => format!("Personalizado ({n})"),
            };
            list.push((value, name));
        }
    }
    if seconds {
        list.sort_unstable_by_key(|mode| mode.0);
    }
    list
}
/// Highest value Windows accepts for a numeric setting.
pub fn limit(id: &str) -> u32 {
    field(id).map_or(100, |rule| u32::try_from(rule.max).unwrap_or(u32::MAX))
}
/// None when this PC does not have the setting.
pub fn read_setting(
    plan: Guid,
    entry: &'static crate::catalog::Entry,
    battery: bool,
) -> Option<Setting> {
    if entry.battery && !battery {
        return None;
    }
    let rule = field(&entry.id).ok()?;
    let key = Key {
        subgroup: rule.subgroup.parse().ok()?,
        setting: rule.setting.parse().ok()?,
        ac: true,
    };
    let ac = WindowsPower.read(plan, key).ok().filter(|_| rule.ac);
    let dc = if battery && rule.dc {
        WindowsPower.read(plan, Key { ac: false, ..key }).ok()
    } else {
        None
    };
    (ac.is_some() || dc.is_some()).then(|| Setting {
        id: &entry.id,
        title: &entry.title,
        ac,
        dc,
        modes: modes(entry, ac, dc),
    })
}
pub fn fields(plan: Guid) -> Vec<Setting> {
    let battery = has_battery();
    crate::catalog::per_plan()
        .filter_map(|entry| read_setting(plan, entry, battery))
        .collect()
}
pub fn battery_present() -> bool {
    has_battery()
}
const PROFILES: &str = "SavedPowerValueProfilesV1";
pub fn saved(
    prefs: &Preferences,
    id: Guid,
) -> Result<std::collections::HashMap<(String, bool), u32>, String> {
    let Some(doc) = prefs.by_plan(PROFILES, id) else {
        return Ok(Default::default());
    };
    let snap = Snapshot::deserialize(doc).map_err(|e| e.to_string())?;
    let table = snap
        .values
        .iter()
        .map(|v| ((v.setting_id.clone(), v.ac), v.value))
        .collect();
    validate(snap, id)?;
    Ok(table)
}
fn prepare(
    edit: &mut Edit,
    plan: Guid,
    s: &Setting,
    ac: Option<bool>,
    value: u32,
) -> Result<Vec<Entry>, String> {
    let rule = field(s.id)?;
    if !s.modes.is_empty() && !s.modes.iter().any(|m| m.0 == value) {
        return Err("Modo inválido".into());
    }
    let profile = edit.profile(
        PROFILES,
        plan,
        json!({"Version":1,"PlanGuid":plan.to_string(),"Values":[]}),
    )?;
    let values = profile
        .get_mut("Values")
        .and_then(|v| v.as_array_mut())
        .ok_or("Perfil inválido")?;
    for side in [true, false] {
        if ac.is_some_and(|a| a != side) {
            continue;
        }
        if (if side { s.ac } else { s.dc }).is_none() {
            return Err("Fonte de energia indisponível".into());
        }
        if let Some(old) = values
            .iter_mut()
            .find(|v| v["SettingId"] == s.id && v["Ac"] == side)
        {
            old["Value"] = json!(value);
        } else {
            values.push(json!({"SettingId":s.id,"Name":s.title,"Setting":rule.setting,"Subgroup":rule.subgroup,"Ac":side,"Value":value}));
        }
    }
    let mut now = Default::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut now) };
    profile["SavedAt"] = json!(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    ));
    let mut entries = validate(
        Snapshot::deserialize(&*profile).map_err(|e| e.to_string())?,
        plan,
    )?;
    entries.retain(|e| {
        Ok(e.key.setting) == rule.setting.parse::<Guid>() && ac.is_none_or(|a| a == e.key.ac)
    });
    if entries.len() != if ac.is_some() { 1 } else { 2 } {
        return Err("Perfil incompleto".into());
    }
    Ok(entries)
}
fn commit(
    io: &mut impl PowerIo,
    plan: Guid,
    entries: &[Entry],
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let old = entries
        .iter()
        .map(|e| {
            Ok(Entry {
                key: e.key,
                value: read_back(io, plan, e)?,
                name: e.name.clone(),
                retry_cpu_zero: e.retry_cpu_zero,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    apply(io, plan, entries, true)?;
    if let Err(err) = save() {
        return match apply(io, plan, &old, true) {
            Ok(()) => Err(format!("{err} Valores anteriores repostos.")),
            Err(undo) => Err(format!("{err} Falha ao repor valores: {undo}")),
        };
    }
    Ok(())
}
pub fn change(
    path: &Path,
    plan: Guid,
    s: &Setting,
    ac: Option<bool>,
    value: u32,
) -> Result<(), String> {
    let _guard = lock_edits()?;
    let mut edit = Edit::open(path)?;
    let entries = prepare(&mut edit, plan, s, ac, value)?;
    commit(&mut WindowsPower, plan, &entries, || edit.save(path, plan))?;
    crate::plans::schedule_check();
    Ok(())
}
pub fn activate_plan(path: &Path, before: Guid, plan: Guid, force: bool) -> Result<bool, String> {
    let _guard = lock_edits()?;
    let mut edit = Edit::open(path)?;
    if !installed(plan)? {
        return Err("Plano indisponível".into());
    }
    require_active(&WindowsPower, before)?;
    let mut io = WindowsPower;
    if before != plan {
        io.activate(plan).map_err(|e| format!("Windows {e}"))?;
    }
    // Logon can only restore one of the configured tray shortcuts.
    let remember = edit.prefs.assigned(plan);
    let result = (|| {
        require_active(&io, plan)?;
        let entries = if force {
            let doc = edit
                .prefs
                .by_plan(PROFILES, plan)
                .ok_or("Perfil indisponível")?;
            let mut list = validate(Snapshot::deserialize(doc).map_err(|e| e.to_string())?, plan)?;
            let battery = has_battery();
            list.retain(|e| e.key.ac || battery);
            if list.is_empty() {
                return Err("Sem valores aplicáveis".into());
            }
            list
        } else {
            profile_entries(&io, plan, &edit.prefs)?
        };
        if !remember {
            return apply(&mut io, plan, &entries, true);
        }
        edit.prefs.data["LastSelectedPowerPlanGuid"] = json!(plan.to_string());
        commit(&mut io, plan, &entries, || edit.save(path, plan))
    })();
    if result.is_err() && before != plan && io.active() == Ok(plan) {
        io.activate(before)
            .map_err(|e| format!("Falha ao repor o plano anterior (Windows {e})."))?;
    }
    result?;
    if before != plan {
        crate::history::plan_changed(&edit.prefs, before, plan, "escolhido na janela");
    }
    crate::plans::schedule_check();
    Ok(remember)
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    use std::fs;
    struct Fake(Guid, u32);
    impl PowerIo for Fake {
        fn active(&self) -> Result<Guid, u32> {
            Ok(self.0)
        }
        fn read(&self, _: Guid, _: Key) -> Result<u32, u32> {
            Ok(self.1)
        }
        fn write(&mut self, _: Guid, _: Key, n: u32) -> Result<(), u32> {
            self.1 = n;
            Ok(())
        }
        fn activate(&mut self, _: Guid) -> Result<(), u32> {
            Ok(())
        }
    }
    #[test]
    fn zero_roundtrip_and_failed_commit() {
        let dir = std::env::temp_dir().join(format!(
            "winhance-edit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("UserPreferences.json");
        let plan: Guid = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
        if let Some(copy) = std::env::var_os("WINHANCE_TEST_COPY") {
            fs::copy(copy, &path).unwrap();
        }
        let mut edit = Edit::open(&path).unwrap();
        let existing = edit
            .prefs
            .by_plan(PROFILES, plan)
            .map(|p| p["Values"].clone())
            .unwrap_or(json!([]));
        edit.prefs.data["Extra"] = json!(123);
        let setting = Setting {
            id: "processor-min-state",
            title: "Estado mínimo do processador",
            ac: Some(5),
            dc: Some(5),
            modes: vec![],
        };
        let entries = prepare(&mut edit, plan, &setting, None, 0).unwrap();
        assert_eq!(entries.len(), 2);
        let mut io = Fake(plan, 5);
        assert!(commit(&mut io, plan, &entries, || edit.persist(&path, || false)).is_err());
        assert_eq!(io.1, 5);
        commit(&mut io, plan, &entries, || edit.persist(&path, || true)).unwrap();
        assert_eq!(io.1, 0);
        assert!(edit.persist(&path, || true).is_err());
        let mut fresh = Edit::open(&path).unwrap();
        assert_eq!(fresh.prefs.data["Extra"], 123);
        assert_eq!(
            prepare(&mut fresh, plan, &setting, Some(true), 10)
                .unwrap()
                .len(),
            1
        );
        fresh.persist(&path, || true).unwrap();
        let saved = Preferences::read(&path).unwrap();
        let entries = validate(
            Snapshot::deserialize(saved.by_plan(PROFILES, plan).unwrap()).unwrap(),
            plan,
        )
        .unwrap();
        let values = &saved.by_plan(PROFILES, plan).unwrap()["Values"];
        for v in existing
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["SettingId"] != setting.id)
        {
            assert!(values.as_array().unwrap().contains(v));
        }
        let minimum = field(setting.id).unwrap().setting.parse::<Guid>().unwrap();
        let both: Vec<_> = entries
            .iter()
            .filter(|e| e.key.setting == minimum)
            .collect();
        assert_eq!(both.len(), 2);
        for entry in both {
            assert_eq!(entry.value, if entry.key.ac { 10 } else { 0 });
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

pub fn validate_import(plan: Guid, data: &serde_json::Value) -> Result<(), String> {
    let entries = validate(
        Snapshot::deserialize(data).map_err(|e| e.to_string())?,
        plan,
    )?;
    for e in entries {
        if let Some(rule) = rules()?
            .iter()
            .find(|r| r.setting.parse() == Ok(e.key.setting))
            && let Some(entry) = crate::catalog::find(&rule.id)
            && !entry.options.is_empty()
            && !rule.id.ends_with("-timeout")
            && !entry.options.iter().any(|option| option.0 == e.value)
            && mode(e.key, e.value).is_none()
        {
            return Err(format!("Modo incompatível · {}", e.name));
        }
    }
    Ok(())
}

#[test]
fn every_catalog_entry_has_a_matching_rule() {
    for entry in crate::catalog::per_plan() {
        let rule = field(&entry.id).unwrap();
        let values = entry.recommended.iter().chain(&entry.default).flatten();
        for value in values.chain(entry.options.iter().map(|option| &option.0)) {
            assert!((rule.min..=rule.max).contains(&u64::from(*value)), "{}", entry.id);
        }
    }
    assert_eq!(crate::catalog::per_plan().count(), rules().unwrap().len());
}
#[test]
fn an_unknown_current_value_stays_selectable() {
    let entry = crate::catalog::find("power-sleep-timeout").unwrap();
    let list = modes(entry, Some(90), Some(5400));
    assert!(list.contains(&(90, "90 s".into())) && list.contains(&(5400, "90 min".into())));
    assert!(list.is_sorted_by_key(|mode| mode.0));
    let boost = crate::catalog::find("processor-performance-boost-mode").unwrap();
    assert_eq!(modes(boost, Some(9), Some(2)).len(), boost.options.len() + 1);
}
