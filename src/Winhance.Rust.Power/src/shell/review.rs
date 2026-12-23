use super::*;
use std::fmt::Write;
use winhance_power::active_scheme;

fn pair(field: &editor::Setting, ac: bool, saved: Option<u32>) -> (String, bool) {
    let current = if ac { field.ac } else { field.dc };
    let text = field.label(current);
    match (current, saved) {
        (Some(a), Some(b)) if a != b => {
            (format!("{text} [guardado {}]", field.label(Some(b))), true)
        }
        (Some(_), None) => (format!("{text} *"), false),
        (None, Some(b)) => (
            format!("indisponível [guardado {}]", field.label(Some(b))),
            false,
        ),
        _ => (text, false),
    }
}
pub fn report() -> Result<String, String> {
    let path = tray::local_app_data()
        .map_err(|e| e.to_string())?
        .join("Winhance/Config/UserPreferences.json");
    let prefs = preferences::Preferences::read(&path).map_err(|e| e.to_string())?;
    let active = active_scheme().map_err(|e| format!("Windows {e}"))?;
    let mut plans = Vec::new();
    if winhance_power::visit_plans(|id, name, _| {
        plans.push((*id, String::from_utf16_lossy(name)));
        true
    }) != 0
        || plans.is_empty()
    {
        return Err("Não foi possível consultar os planos.".into());
    }
    plans.sort_by_key(|(id, _)| *id != active);
    let mut lines = std::collections::BTreeMap::<&str, Vec<String>>::new();
    let mut conflicts = Vec::new();
    let mut rates = String::new();
    for (plan, name) in plans {
        let saved = power::saved(&prefs, plan).map_err(|e| format!("{name} · {e}"))?;
        let title = if plan == active {
            format!("{name} (ativo)")
        } else {
            name
        };
        let hz = options::saved_rates(&prefs, plan)
            .into_iter()
            .map(|(_, n)| n)
            .collect::<std::collections::BTreeSet<_>>();
        let _ = writeln!(
            rates,
            "  {title}    {}",
            if hz.is_empty() {
                "—".to_string()
            } else {
                hz.iter()
                    .map(|n| format!("{n} Hz"))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        );
        for field in power::fields(plan) {
            let side = |ac| pair(&field, ac, saved.get(&(field.id.into(), ac)).copied());
            let (ac, a) = side(true);
            let (dc, b) = side(false);
            let line = format!("  {title}    {ac}  /  {dc}");
            if a || b {
                conflicts.push(format!("{} · {line}", field.title))
            }
            lines.entry(field.title).or_default().push(line);
        }
    }
    if active_scheme() != Ok(active) {
        return Err("O plano mudou. Volte a comparar.".into());
    }
    let mut output = format!(
        "{} diferenças entre o Windows e os valores guardados\nCorrente / Bateria   ·   * sem valor guardado   ·   — indisponível\n",
        conflicts.len()
    );
    if prefs.using_backup() {
        output.push_str("A usar a cópia de segurança das preferências.\n")
    }
    let _ = writeln!(
        output,
        "Correção automática da CPU · {}",
        if prefs.enabled("ReapplySavedPowerValues") && !prefs.using_backup() {
            "Ativa"
        } else {
            "Inativa"
        }
    );
    let _ = writeln!(
        output,
        "Utilitários conhecidos em execução · {}\nA presença de um utilitário não identifica a origem da alteração.",
        utilities()
    );
    for item in conflicts {
        let _ = writeln!(output, "\n{item}");
    }
    let _ = writeln!(output, "\nFrequências guardadas por plano\n{rates}");
    for (title, rows) in lines {
        let _ = writeln!(output, "{title}\n{}\n", rows.join("\n"));
    }
    Ok(output.replace('\n', "\r\n"))
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => {
                theme::dialog_color(msg, wp).unwrap_or(0)
            }
            WM_INITDIALOG => {
                theme::dialog_start(h, &[303, 1]);
                SetWindowTextW(h, w!("Comparar os planos com o Windows"));
                SetDlgItemTextW(h, 303, lp as _);
                SetFocus(GetDlgItem(h, 303));
                SendDlgItemMessageW(h, 303, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, 0);
                0
            }
            WM_CLOSE => {
                EndDialog(h, 1);
                1
            }
            WM_COMMAND if matches!(wp & 65535, 1 | 2) => {
                EndDialog(h, 1);
                1
            }
            _ => 0,
        }
    }
}
pub fn show(h: HWND) -> Result<(), String> {
    let data = wide(&report()?);
    if unsafe {
        DialogBoxParamW(
            GetModuleHandleW(null()),
            202usize as _,
            h,
            Some(dialog),
            data.as_ptr() as isize,
        )
    } < 0
    {
        return Err("Não foi possível abrir o relatório".into());
    }
    Ok(())
}
#[test]
fn distinguishes_zero_missing_and_mismatch() {
    let field = editor::Setting {
        id: "processor-min-state",
        title: "CPU",
        ac: Some(0),
        dc: None,
        modes: vec![],
    };
    assert_eq!(pair(&field, true, Some(0)), ("0%".into(), false));
    assert!(pair(&field, true, Some(5)).1);
    assert!(!pair(&field, false, Some(5)).1);
    assert!(!pair(&field, true, None).1);
}
#[test]
fn installed_report_is_read_only() {
    if std::env::var_os("WINHANCE_DIALOG_EXE").is_some() {
        let text = report().unwrap();
        assert!(text.contains("(ativo)") && text.contains("Estado mínimo"));
        println!("{}", text.split("Frequências guardadas").next().unwrap());
    }
}

fn utilities() -> String {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut names = std::collections::BTreeSet::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return "Consulta indisponível".into();
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
            if matches!(
                exe.to_ascii_lowercase().as_str(),
                "controlcenter.exe"
                    | "controlcenter3.exe"
                    | "controlcenter4.exe"
                    | "gcc.exe"
                    | "gccservice.exe"
                    | "gigabytecontrolcenter.exe"
                    | "clevo.service.exe"
                    | "xtuservice.exe"
                    | "throttlestop.exe"
                    | "armourycrate.exe"
                    | "lenovovantage.exe"
                    | "msi.center.exe"
                    | "g-helper.exe"
            ) {
                names.insert(exe);
            }
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    if names.is_empty() {
        "Nenhum reconhecido".into()
    } else {
        names.into_iter().collect::<Vec<_>>().join(", ")
    }
}
