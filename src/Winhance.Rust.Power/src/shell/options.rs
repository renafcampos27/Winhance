#[path = "migration.rs"]
mod migration;
use super::*;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{System::Registry::*, UI::Controls::Dialogs::*};
use winhance_power::Guid;

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("Winhance Rust Energy");
fn check(code: u32) -> Result<(), String> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32).to_string())
    }
}
fn command(path: &Path) -> Result<Vec<u16>, String> {
    let text = wide(&format!(
        "\"{}\" --native-logon",
        path.to_str().ok_or("Caminho inválido")?
    ));
    if text.len() > 260 {
        return Err("Mova o programa para um caminho mais curto.".into());
    }
    Ok(text)
}
fn registered() -> Result<Option<Vec<u16>>, String> {
    let mut buf = vec![0u16; 512];
    let mut len = 1024;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    check(code)?;
    buf.truncate(len as usize / 2);
    Ok(Some(buf))
}
fn toggle(old: Option<Vec<u16>>, cmd: Vec<u16>) -> Result<(), String> {
    if registered()? != old {
        return Err("O registo de arranque mudou.".into());
    }
    let enable = old.as_ref() != Some(&cmd);
    check(unsafe {
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                cmd.as_ptr().cast(),
                (cmd.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME)
        }
    })?;
    if registered()? != enable.then_some(cmd) {
        return Err("Registo de arranque não confirmado".into());
    }
    Ok(())
}
const CPU: &str = "SavedPowerValueProfilesV1";
const HZ: &str = "DisplayRefreshProfilesV1";
pub fn read_prefs() -> preferences::Preferences {
    tray::local_app_data()
        .and_then(|d| {
            preferences::Preferences::read(&d.join("Winhance/Config/UserPreferences.json"))
        })
        .unwrap_or_default()
}
pub fn saved_rates(p: &preferences::Preferences, id: Guid) -> Vec<(String, u32)> {
    p.by_plan(HZ, id)
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some((
                v["MonitorId"].as_str()?.to_owned(),
                u32::try_from(v["Hertz"].as_u64()?).ok()?,
            ))
        })
        .collect()
}
fn backup(data: &Value) -> Value {
    let profiles = |key: &str| {
        data.get(key)
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(|| json!({}))
    };
    json!({"WinhanceEnergy":1,CPU:profiles(CPU),HZ:profiles(HZ)})
}
fn merge(data: &mut Value, doc: &Value) -> Result<(), String> {
    if doc["WinhanceEnergy"] != 1 {
        return Err("Escolha uma cópia de energia Rust v1.".into());
    }
    let mut next = data.clone();
    let mut count = 0;
    for key in [CPU, HZ] {
        let mut seen = std::collections::HashSet::new();
        for (plan, v) in doc[key].as_object().ok_or("Formato de perfil inválido")? {
            let id = plan.parse::<Guid>()?;
            if !seen.insert(id) {
                return Err("Plano duplicado".into());
            }
            if key == CPU {
                power::validate_import(id, v)?
            } else {
                display::validate_import(v)?
            }
            if next.get(key).is_none() {
                next[key] = json!({})
            }
            let map = next[key].as_object_mut().ok_or("Perfil local inválido")?;
            map.retain(|k, _| k.parse::<Guid>() != Ok(id));
            map.insert(id.to_string(), v.clone());
            count += 1;
        }
    }
    if count == 0 {
        return Err("Sem perfis de energia guardados".into());
    }
    *data = next;
    Ok(())
}
fn picker(h: HWND, export: bool, plan: Option<Guid>) -> Result<Option<PathBuf>, String> {
    let mut buf = vec![0u16; 32768];
    if export {
        let name = wide(&plan.map_or("Winhance-Energia.json".into(), |id| {
            format!("Winhance-{id}.json")
        }));
        buf[..name.len()].copy_from_slice(&name)
    }
    let mut dlg = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrFilter: w!("Winhance Energia (*.json)\0*.json\0"),
        lpstrDefExt: w!("json"),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if export {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    if unsafe {
        if export {
            GetSaveFileNameW(&mut dlg)
        } else {
            GetOpenFileNameW(&mut dlg)
        }
    } == 0
    {
        let error = unsafe { CommDlgExtendedError() };
        return if error == 0 {
            Ok(None)
        } else {
            Err(format!("Janela de ficheiros · Windows {error}"))
        };
    }
    let n = buf.iter().position(|&x| x == 0).ok_or("Caminho inválido")?;
    Ok(Some(OsString::from_wide(&buf[..n]).into()))
}
pub fn open_target(h: HWND, target: &str) -> Result<(), String> {
    let code = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            h,
            w!("open"),
            wide(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if code as isize <= 32 {
        return Err(format!("Não foi possível abrir {target}"));
    }
    Ok(())
}
pub const VERSION: &str = "26.06.12.27.12";
#[test]
fn the_file_carries_the_same_version_in_words_and_numbers() {
    let resource = include_str!("preview.rc");
    let parts: Vec<&str> = VERSION.split('.').collect();
    let number = |n: usize| parts[n].parse::<u32>().unwrap();
    let last = number(3) * 100 + number(4);
    let numbers = format!("{},{},{},{last}", number(0), number(1), number(2));
    assert!(
        resource.contains(&format!("FILEVERSION {numbers}")),
        "{numbers}"
    );
    assert!(resource.contains(&format!("PRODUCTVERSION {numbers}")));
    assert_eq!(resource.matches(&format!("\"{VERSION}\"")).count(), 2);
}
pub const RELEASES: &str = "https://github.com/renafcampos27/Winhance/releases";

pub enum Startup {
    On,
    Off,
    /// The entry starts an older version.
    Other,
}
fn own_command() -> Result<Vec<u16>, String> {
    command(&std::env::current_exe().map_err(|e| e.to_string())?)
}
pub fn startup() -> Result<Startup, String> {
    let own = own_command()?;
    Ok(match registered()? {
        None => Startup::Off,
        Some(entry) if entry == own => Startup::On,
        Some(_) => Startup::Other,
    })
}
pub fn toggle_startup(h: HWND) -> Result<Option<&'static str>, String> {
    let own = own_command()?;
    let old = registered()?;
    if old.is_some()
        && old.as_ref() != Some(&own)
        && !confirm(
            h,
            "O arranque usa outra versão do Winhance. Passar a usar esta?",
        )
    {
        return Ok(None);
    }
    if old.as_ref() != Some(&own)
        && tray::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Startup)
            .is_ok_and(|dir| dir.join("Winhance.lnk").exists())
        && !confirm(
            h,
            "Já existe um atalho Winhance no arranque. Se ainda estiver ativo, desative-o primeiro nas Aplicações de arranque do Windows para evitar que abra a versão anterior. Registar esta versão agora?",
        )
    {
        return Ok(None);
    }
    let enabling = old.as_ref() != Some(&own);
    toggle(old, own)?;
    Ok(Some(if enabling {
        "O Winhance inicia com o Windows."
    } else {
        "O Winhance já não inicia com o Windows."
    }))
}
pub fn set_slot(path: &Path, slot: usize, plan: Guid) -> Result<(), String> {
    let mut edit = editor::Edit::open(path)?;
    edit.prefs.data["TrayPowerPlanGuids"] = place(&edit.prefs.data, slot, plan);
    if let Some(last) = edit.prefs.data["LastSelectedPowerPlanGuid"]
        .as_str()
        .and_then(|v| v.parse().ok())
        && !edit.prefs.assigned(last)
    {
        edit.prefs.data["LastSelectedPowerPlanGuid"] = json!("");
    }
    edit.persist(path, || true)
}
/// A plan already in another shortcut trades places.
fn place(data: &Value, slot: usize, plan: Guid) -> Value {
    let mut slots = data["TrayPowerPlanGuids"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    slots.resize(3, Value::Null);
    if let Some(old) = slots
        .iter()
        .position(|v| v.as_str().and_then(|v| v.parse().ok()) == Some(plan))
    {
        slots.swap(old, slot);
    }
    slots[slot] = json!(plan.to_string());
    Value::Array(slots)
}
fn outside_settings(path: &Path, target: &Path) -> Result<(), String> {
    let folder = |p: &Path| p.parent().and_then(|dir| dir.canonicalize().ok());
    if folder(target) == folder(path) {
        return Err("Escolha uma pasta fora da configuração do Winhance.".into());
    }
    Ok(())
}
pub fn export_all(h: HWND, path: &Path, portable: bool) -> Result<Option<&'static str>, String> {
    let Some(target) = picker(h, true, None)? else {
        return Ok(None);
    };
    outside_settings(path, &target)?;
    let edit = editor::Edit::open(path)?;
    let mut doc = backup(&edit.prefs.data);
    if portable {
        migration::include_shortcuts(&mut doc, &edit.prefs.data)?;
    }
    migration::label_profiles(&mut doc)?;
    merge(&mut json!({}), &doc)?;
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    winhance_power::storage::write_json_atomic(&target, None, &bytes, || true)
        .map_err(|e| e.to_string())?;
    Ok(Some("Perfis exportados."))
}
pub fn import(h: HWND, anchor: HWND, path: &Path) -> Result<Option<&'static str>, String> {
    let mut edit = editor::Edit::open(path)?;
    let Some(source) = picker(h, false, None)? else {
        return Ok(None);
    };
    if source.metadata().map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
        return Err("O ficheiro é demasiado grande para ser um perfil.".into());
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(source).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let Some(extras) = migration::prepare(h, anchor, &mut edit.prefs.data, &doc)? else {
        return Ok(None);
    };
    edit.persist(path, || true)?;
    if extras {
        unsafe {
            let tray = FindWindowW(w!("WinhanceRustResidentV1"), null());
            if !tray.is_null() {
                PostMessageW(tray, WM_APP + 18, 0, 0);
            }
        }
        Ok(Some(
            "Cópia importada. Reveja as teclas e a automação antes de as ativar.",
        ))
    } else {
        Ok(Some("Perfis importados. Ative o plano para os aplicar."))
    }
}
/// The energy profiles of every copy that can be read, with a name for the menu.
/// A damaged copy is left out. The others can still help.
fn offers(path: &Path) -> Vec<(String, Value)> {
    let last = (
        "Antes da última gravação".to_owned(),
        path.with_extension("json.bak"),
    );
    let days = preferences::copies(path).into_iter().map(|(day, file)| {
        let date: Vec<_> = day.rsplit('-').collect();
        (format!("Antes das alterações de {}", date.join("/")), file)
    });
    std::iter::once(last)
        .chain(days)
        // A file that is missing would be read as empty preferences.
        .filter(|(_, file)| file.is_file())
        .filter_map(|(name, file)| {
            let (bytes, _) = winhance_power::storage::read_preferences(&file).ok()?;
            Some((name, backup(&serde_json::from_slice(&bytes).ok()?)))
        })
        .collect()
}
pub fn recover(h: HWND, anchor: HWND, path: &Path) -> Result<Option<&'static str>, String> {
    let mut edit = editor::Edit::open(path)?;
    if edit.prefs.using_backup() {
        if !confirm(
            h,
            "As preferências principais estão danificadas ou em falta. Repor a cópia completa e preservar o original, se existir?",
        ) {
            return Ok(None);
        }
        edit.persist(path, || true)?;
        return Ok(Some("Preferências recuperadas da cópia local."));
    }
    let now = backup(&edit.prefs.data);
    let found = offers(path);
    if found.is_empty() {
        return Err("Ainda não existe uma cópia local.".into());
    }
    let items: Vec<_> = found
        .iter()
        .map(|(name, doc)| {
            let same = *doc == now;
            let note = if same {
                " · igual ao que tem agora"
            } else {
                ""
            };
            let mut item = crate::ui::choice(format!("{name}{note}"), false);
            item.enabled = !same;
            item
        })
        .collect();
    let Some(index) = crate::ui::menu(h, anchor, false, &items) else {
        return Ok(None);
    };
    let (name, doc) = &found[index];
    merge(&mut edit.prefs.data, doc)?;
    let text = format!(
        "Recuperar os perfis de energia? Cópia: {}. As restantes preferências serão mantidas.",
        name.to_lowercase()
    );
    if !confirm(h, &text) {
        return Ok(None);
    }
    edit.persist(path, || true)?;
    Ok(Some("Perfis recuperados. Ative o plano para os aplicar."))
}
pub fn confirm(h: HWND, text: &str) -> bool {
    unsafe {
        MessageBoxW(
            h,
            wide(text).as_ptr(),
            w!("Winhance"),
            MB_YESNO | MB_DEFBUTTON2,
        ) == IDYES
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_paths() {
        let cmd = command(Path::new("C:/Program Files/Winhance.exe")).unwrap();
        assert_eq!(
            cmd,
            wide(r#""C:/Program Files/Winhance.exe" --native-logon"#)
        );
        assert!(command(Path::new(&"x".repeat(265))).is_err());
    }
    #[test]
    fn the_list_of_copies_names_the_days_and_skips_damaged_ones() {
        let root = std::env::temp_dir().join(format!("winhance-offers-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Copias")).unwrap();
        let path = root.join("UserPreferences.json");
        let plan = "381b4222-f694-41f0-9685-ff5bb260df2e";
        let state = |hz: u32| json!({"Other": 1, HZ: {plan: [{"MonitorId":"panel","Hertz":hz}]}});
        let write = |name: &str, text: String| std::fs::write(root.join(name), text).unwrap();
        assert!(offers(&path).is_empty());
        write("UserPreferences.json.bak", state(60).to_string());
        write(
            "Copias/UserPreferences-2026-12-28.json",
            state(75).to_string(),
        );
        write(
            "Copias/UserPreferences-2026-12-29.json",
            state(144).to_string(),
        );
        write("Copias/UserPreferences-2026-12-27.json", "{broken".into());
        let found = offers(&path);
        let names: Vec<_> = found.iter().map(|copy| copy.0.as_str()).collect();
        let want = [
            "Antes da última gravação",
            "Antes das alterações de 29/12/2026",
            "Antes das alterações de 28/12/2026",
        ];
        assert_eq!(names, want);
        // The chosen copy brings its profiles back and nothing else.
        let mut now = json!({"Other": 2, HZ: {plan: [{"MonitorId":"panel","Hertz":144}]}});
        assert_eq!(found[1].1, backup(&now), "this one is shown as equal");
        merge(&mut now, &found[2].1).unwrap();
        assert_eq!((&now[HZ], &now["Other"]), (&state(75)[HZ], &json!(2)));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn profile_roundtrip() {
        let mut original = json!({"Other":"keep","DisplayRefreshProfilesV1":{"381b4222-f694-41f0-9685-ff5bb260df2e":[{"MonitorId":"panel","Hertz":60}]}});
        if let Some(copy) = std::env::var_os("WINHANCE_TEST_COPY") {
            original = preferences::Preferences::read(Path::new(&copy))
                .unwrap()
                .data;
        }
        let mut dst = json!({"Other":123});
        let mut doc = backup(&original);
        assert!(doc.get("Other").is_none());
        merge(&mut dst, &doc).unwrap();
        assert_eq!(backup(&dst), doc);
        assert_eq!(dst["Other"], 123);
        let before = dst.clone();
        doc[HZ] = json!({"381b4222-f694-41f0-9685-ff5bb260df2e":[{"MonitorId":"panel","Hertz":0}]});
        assert!(merge(&mut dst, &doc).is_err());
        assert_eq!(dst, before);
    }
}

pub fn export_plan(h: HWND, path: &Path, plan: Guid) -> Result<Option<&'static str>, String> {
    let Some(target) = picker(h, true, Some(plan))? else {
        return Ok(None);
    };
    outside_settings(path, &target)?;
    let mut edit = editor::Edit::open(path)?;
    power::fill_missing(&mut edit, plan)?;
    let mut doc = single(&edit.prefs, plan)?;
    migration::label_profiles(&mut doc)?;
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    winhance_power::storage::write_json_atomic(&target, None, &bytes, || true)
        .map_err(|e| e.to_string())?;
    Ok(Some("Perfil exportado."))
}
fn single(prefs: &preferences::Preferences, plan: Guid) -> Result<Value, String> {
    let mut doc = json!({"WinhanceEnergy":1,CPU:{},HZ:{}});
    for key in [CPU, HZ] {
        if let Some(v) = prefs.by_plan(key, plan) {
            doc[key][plan.to_string()] = v.clone();
        }
    }
    merge(&mut json!({}), &doc)?;
    Ok(doc)
}
#[test]
fn export_isolated() {
    let id: Guid = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
    let mut prefs = preferences::Preferences::default();
    prefs.data = json!({HZ:{id.to_string():[{"MonitorId":"A","Hertz":60}],"c51adc05-52c5-4ab1-ba65-74dde71bf717":[{"MonitorId":"B","Hertz":144}]},"Private":123});
    let doc = single(&prefs, id).unwrap();
    assert_eq!(doc[HZ].as_object().unwrap().len(), 1);
    assert!(doc.get("Private").is_none());
}

#[test]
fn a_repeated_shortcut_swaps_places() {
    let ids = [
        "381b4222-f694-41f0-9685-ff5bb260df2e",
        "c51adc05-52c5-4ab1-ba65-74dde71bf717",
        "9aee83ba-3a57-4b4c-840a-e0267f1c4a86",
    ];
    let data = json!({"TrayPowerPlanGuids": ids});
    assert_eq!(
        place(&data, 0, ids[2].parse().unwrap()),
        json!([ids[2], ids[1], ids[0]])
    );
    assert_eq!(
        place(&json!({}), 1, ids[0].parse().unwrap()),
        json!([null, ids[0], null])
    );
}
