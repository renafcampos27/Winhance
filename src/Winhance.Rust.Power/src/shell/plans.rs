use super::*;
use serde_json::json;
use std::path::Path;
use windows_sys::Win32::System::Power::*;
use winhance_power::{Guid, visit_plans};

pub fn schedule_check() {
    unsafe {
        let h = FindWindowW(w!("WinhanceRustResidentV1"), null());
        if !h.is_null() {
            PostMessageW(h, WM_APP + 17, 0, 0);
        }
    }
}
fn valid(text: &str) -> bool {
    !text.trim().is_empty()
        && text.encode_utf16().count() <= 96
        && !text.chars().any(char::is_control)
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
                theme::dialog_color(msg, wp).unwrap_or(0)
            }
            WM_INITDIALOG => {
                theme::dialog_start(h, &[304, 1, 2]);
                SetWindowTextW(h, w!("Nome do plano"));
                SetWindowLongPtrW(h, GWLP_USERDATA, lp);
                let name = &*(lp as *const String);
                SetDlgItemTextW(h, 304, wide(name).as_ptr());
                SendDlgItemMessageW(
                    h,
                    304,
                    windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT,
                    96,
                    0,
                );
                SetFocus(GetDlgItem(h, 304));
                SendDlgItemMessageW(h, 304, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
                0
            }
            WM_COMMAND if wp & 65535 == 1 => {
                let mut buf = [0u16; 98];
                let n = GetDlgItemTextW(h, 304, buf.as_mut_ptr(), 98);
                let text = String::from_utf16_lossy(&buf[..n as usize]);
                if valid(&text) {
                    *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut String) = text.trim().into();
                    EndDialog(h, 1);
                } else {
                    MessageBoxW(
                        h,
                        w!("Introduza um nome válido."),
                        w!("Winhance"),
                        MB_ICONWARNING,
                    );
                }
                1
            }
            WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || wp & 65535 == 2 => {
                EndDialog(h, 0);
                1
            }
            _ => 0,
        }
    }
}
fn names() -> Result<Vec<(Guid, String)>, String> {
    let mut out = vec![];
    let status = visit_plans(|id, name, _| {
        out.push((*id, String::from_utf16_lossy(name)));
        true
    });
    if status != 0 {
        return Err(format!("Windows {status}"));
    }
    Ok(out)
}
fn rename(id: Guid, title: &str) -> Result<(), String> {
    let data = wide(title);
    let status = unsafe {
        PowerWriteFriendlyName(
            null_mut(),
            &id.windows(),
            null(),
            null(),
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    if status != 0 {
        return Err(format!("Não foi possível mudar o nome · Windows {status}"));
    }
    if !names()?.iter().any(|(key, n)| *key == id && n == title) {
        return Err("Nome não confirmado pelo Windows".into());
    }
    Ok(())
}
#[derive(Clone, Copy, PartialEq)]
pub enum Task {
    New,
    Copy,
    Rename,
}
pub fn manage(
    h: HWND,
    path: &Path,
    source: Guid,
    title: &str,
    task: Task,
) -> Result<Option<&'static str>, String> {
    let mut name = match task {
        Task::New => "Novo plano".to_string(),
        Task::Copy => format!("{title} · Cópia"),
        Task::Rename => title.to_owned(),
    };
    let status = unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            203usize as _,
            h,
            Some(dialog),
            (&mut name as *mut String) as isize,
        )
    };
    if status < 0 {
        return Err("Janela indisponível".into());
    }
    if status == 0 {
        return Ok(None);
    }
    let existing = names()?;
    if !existing.iter().any(|(id, n)| *id == source && n == title) {
        return Err("O plano mudou. Prima F5.".into());
    }
    if existing
        .iter()
        .any(|(_, n)| n.to_lowercase() == name.to_lowercase())
    {
        return Err("Esse nome já está em uso.".into());
    }
    if task == Task::Rename {
        rename(source, &name)?;
        return Ok(Some("Nome alterado."));
    }
    let mut edit = editor::Edit::open(path)?;
    let mut ptr = null_mut();
    let code = unsafe { PowerDuplicateScheme(null_mut(), &source.windows(), &mut ptr) };
    if code != 0 || ptr.is_null() {
        return Err(format!("Falha ao criar o plano · Windows {code}"));
    }
    let new = unsafe {
        let id = *ptr.cast::<Guid>();
        LocalFree(ptr.cast());
        id
    };
    if existing.iter().any(|(id, _)| *id == new) {
        return Err("O Windows não devolveu um plano novo.".into());
    }
    let result = (|| {
        rename(new, &name)?;
        if task == Task::Copy && clone_profiles(&mut edit, source, new)? {
            edit.persist(path, || power::installed(new) == Ok(true))?;
        }
        Ok(Some("Plano criado. O plano ativo não mudou."))
    })();
    if result.is_err() && winhance_power::active_scheme().is_ok_and(|id| id != new) {
        let status = unsafe { PowerDeleteScheme(null_mut(), &new.windows()) };
        if status != 0 {
            return Err(format!("Criação incompleta. Verifique o plano {name}."));
        }
    }
    result
}
fn clone_profiles(edit: &mut editor::Edit, source: Guid, new: Guid) -> Result<bool, String> {
    let mut copied = false;
    for key in ["SavedPowerValueProfilesV1", "DisplayRefreshProfilesV1"] {
        if let Some(mut item) = edit.prefs.by_plan(key, source).cloned() {
            if edit.prefs.by_plan(key, new).is_some() {
                return Err("O perfil já existe".into());
            }
            if key == "SavedPowerValueProfilesV1" {
                power::validate_import(source, &item)?;
                item["PlanGuid"] = json!(new.to_string());
            } else {
                display::validate_import(&item)?;
            }
            edit.profile(key, new, item)?;
            copied = true;
        }
    }
    Ok(copied)
}
#[test]
fn names_checked() {
    assert!(!valid("  "));
    assert!(!valid("a\nb"));
    assert!(valid("Equilibrado · Trabalho"));
}

#[test]
fn copied_profiles_are_independent() {
    let a: Guid = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
    let b: Guid = "c51adc05-52c5-4ab1-ba65-74dde71bf717".parse().unwrap();
    let path = std::env::temp_dir()
        .join(format!("win17-no-file-{}", std::process::id()))
        .join("UserPreferences.json");
    let mut edit = editor::Edit::open(&path).unwrap();
    let key = "DisplayRefreshProfilesV1";
    edit.prefs.data = json!({key:{a.to_string():[{"MonitorId":"panel","Hertz":144}]}});
    assert!(clone_profiles(&mut edit, a, b).unwrap());
    edit.prefs.data[key][b.to_string()][0]["Hertz"] = json!(60);
    assert_eq!(edit.prefs.by_plan(key, a).unwrap()[0]["Hertz"], 144);
    assert!(clone_profiles(&mut edit, a, b).is_err());
}
