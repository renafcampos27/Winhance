//! Changes to the automatic plan rules. The tray process applies them.
use super::*;
use crate::automation::{App, Config, KEY, file_name};
use std::path::Path;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use winhance_power::Guid;

pub const LEVELS: [u8; 8] = [10, 15, 20, 25, 30, 40, 50, 60];

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Toggle,
    Source(bool, Option<Guid>),
    LowPlan(Option<Guid>),
    LowLevel(u8),
    AppPlan(usize, Guid),
    First(usize),
    Remove(usize),
    Add(String, Guid),
}

fn change(config: &mut Config, change: Change) {
    match change {
        Change::Toggle => config.enabled = !config.enabled,
        Change::Source(ac, plan) => {
            let slot = if ac {
                &mut config.ac_plan
            } else {
                &mut config.battery_plan
            };
            *slot = plan.map(|id| id.to_string());
        }
        Change::LowPlan(None) => {
            config.low_battery_plan = None;
            config.low_battery_percent = None;
        }
        Change::LowPlan(Some(id)) => {
            config.low_battery_plan = Some(id.to_string());
            config.low_battery_percent.get_or_insert(20);
        }
        Change::LowLevel(percent) => config.low_battery_percent = Some(percent),
        Change::AppPlan(index, id) => {
            if let Some(app) = config.apps.get_mut(index) {
                app.plan = id.to_string();
            }
        }
        Change::First(index) => {
            if index < config.apps.len() {
                config.apps[..=index].rotate_right(1);
            }
        }
        Change::Remove(index) => {
            if index < config.apps.len() {
                config.apps.remove(index);
            }
        }
        Change::Add(path, id) => {
            let plan = id.to_string();
            match config
                .apps
                .iter_mut()
                .find(|app| app.path.eq_ignore_ascii_case(&path))
            {
                Some(app) => app.plan = plan,
                None => config.apps.push(App { path, plan }),
            }
        }
    }
}

unsafe extern "system" fn window(h: HWND, list: LPARAM) -> i32 {
    unsafe {
        if IsWindowVisible(h) != 0
            && GetWindowTextLengthW(h) > 0
            && GetWindow(h, GW_OWNER).is_null()
        {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            (*(list as *mut Vec<u32>)).push(pid);
        }
    }
    1
}
pub fn open_apps() -> Vec<String> {
    let mut pids: Vec<u32> = Vec::new();
    unsafe { EnumWindows(Some(window), &mut pids as *mut _ as LPARAM) };
    pids.sort_unstable();
    pids.dedup();
    let windows = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".into())
        .to_lowercase()
        + "\\";
    let mut paths: Vec<_> = pids
        .into_iter()
        .filter(|pid| *pid != std::process::id())
        .filter_map(crate::watch::process_path)
        .filter(|path| !path.to_lowercase().starts_with(&windows))
        .collect();
    paths.sort_by_key(|path| (file_name(path).to_lowercase(), path.to_lowercase()));
    paths.dedup();
    paths
}

pub fn browse(h: HWND) -> Result<Option<String>, String> {
    let mut buffer = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrFilter: w!("Aplicações (*.exe)\0*.exe\0"),
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(None),
            error => Err(format!("Janela de ficheiros · Windows {error}")),
        };
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(0);
    let path = String::from_utf16(&buffer[..end]).map_err(|_| "Caminho inválido")?;
    if !path.to_lowercase().ends_with(".exe") {
        return Err("Escolha um ficheiro .exe".into());
    }
    Ok(Some(path))
}

pub fn save(path: &Path, next: Change) -> Result<(), String> {
    let mut edit = editor::Edit::open(path)?;
    let mut config = Config::read(&edit.prefs.data)
        .map_err(|e| format!("As regras de automação guardadas são inválidas. {e}"))?;
    change(&mut config, next);
    edit.prefs.data[KEY] = serde_json::to_value(&config).map_err(|e| e.to_string())?;
    edit.persist(path, || true)?;
    plans::schedule_check();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Guid {
        format!("381b4222-f694-41f0-9685-ff5bb260df{n:02x}")
            .parse()
            .unwrap()
    }

    #[test]
    fn choices_update_only_their_own_rule() {
        let mut config = Config::default();
        change(&mut config, Change::LowPlan(Some(id(1))));
        assert_eq!(config.low_battery_percent, Some(20));
        change(&mut config, Change::LowLevel(30));
        change(&mut config, Change::LowPlan(Some(id(2))));
        assert_eq!(config.low_battery_percent, Some(30));
        change(&mut config, Change::Source(true, Some(id(3))));
        change(&mut config, Change::LowPlan(None));
        assert_eq!(config.low_battery_percent, None);
        assert_eq!(config.ac_plan, Some(id(3).to_string()));
        assert!(!config.enabled);
    }

    #[test]
    fn apps_are_unique_and_can_be_reordered() {
        let mut config = Config::default();
        for path in ["a.exe", "b.exe", "c.exe", "A.EXE"] {
            change(&mut config, Change::Add(path.into(), id(1)));
        }
        change(&mut config, Change::First(2));
        let order: Vec<_> = config.apps.iter().map(|a| a.path.as_str()).collect();
        assert_eq!(order, ["c.exe", "a.exe", "b.exe"]);
        change(&mut config, Change::Remove(1));
        change(&mut config, Change::Remove(9));
        assert_eq!(config.apps.len(), 2);
    }

    #[test]
    fn open_apps_have_full_paths() {
        for path in open_apps() {
            assert!(path.contains('\\'));
        }
    }
}
