//! Options of the whole PC, shared by every plan. Reading needs no rights. Each
//! change starts this program again as administrator for that single write.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    System::{Power::*, Registry::*, Threading::*},
    UI::{Input::KeyboardAndMouse::EnableWindow, Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

pub const ARGUMENT: &str = "--system-option";
const HIBERNATION: &str = "power-hibernation-enable";
const FAST_STARTUP: &str = "power-fast-startup";
const HIBERNATE_BUTTON: &str = "start-power-hibernate-option";
const LOCK_BUTTON: &str = "start-power-lock-option";

const POWER: &str = r"SYSTEM\CurrentControlSet\Control\Power";
const FLYOUT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings";

struct Rule {
    id: &'static str,
    key: &'static str,
    name: &'static str,
    on: u32,
    off: u32,
    /// What Windows does when the value does not exist.
    missing: bool,
}
const fn rule(
    id: &'static str,
    key: &'static str,
    name: &'static str,
    (on, off): (u32, u32),
    missing: bool,
) -> Rule {
    Rule {
        id,
        key,
        name,
        on,
        off,
        missing,
    }
}
const RULES: [Rule; 6] = [
    rule(HIBERNATION, POWER, "HibernateEnabled", (1, 0), false),
    // The original treats a missing value as on, but Windows then does full boots.
    rule(
        FAST_STARTUP,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
        "HiberbootEnabled",
        (1, 0),
        false,
    ),
    rule(
        HIBERNATE_BUTTON,
        FLYOUT,
        "ShowHibernateOption",
        (1, 0),
        false,
    ),
    rule(
        "power-throttling",
        r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling",
        "PowerThrottlingOff",
        (0, 1),
        true,
    ),
    rule(LOCK_BUTTON, FLYOUT, "ShowLockOption", (1, 0), true),
    rule(
        "start-power-sleep-option",
        FLYOUT,
        "ShowSleepOption",
        (1, 0),
        true,
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub id: &'static str,
    pub on: bool,
    /// Why the option cannot be changed now.
    pub blocked: Option<&'static str>,
}
struct Machine {
    can_hibernate: bool,
    hibernation: bool,
    can_lock: bool,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn read_number(root: HKEY, key: &str, name: &str) -> Result<Option<u32>, u32> {
    let mut value = 0u32;
    let mut size = 4;
    match unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    } {
        0 => Ok(Some(value)),
        ERROR_FILE_NOT_FOUND => Ok(None),
        error => Err(error),
    }
}
fn write_number(root: HKEY, key: &str, name: &str, value: u32) -> Result<(), u32> {
    let mut handle = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            wide(key).as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut handle,
            null_mut(),
        )
    };
    if status != 0 {
        return Err(status);
    }
    let status = unsafe {
        let status = RegSetValueExW(
            handle,
            wide(name).as_ptr(),
            0,
            REG_DWORD,
            (&value as *const u32).cast(),
            4,
        );
        RegCloseKey(handle);
        status
    };
    if status != 0 {
        return Err(status);
    }
    match read_number(root, key, name)? {
        Some(now) if now == value => Ok(()),
        _ => Err(ERROR_INVALID_DATA),
    }
}

fn machine() -> Machine {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    let known = unsafe { GetPwrCapabilities(&mut caps) };
    let lock = read_number(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon",
        "DisableLockWorkstation",
    );
    Machine {
        can_hibernate: known && caps.SystemS4,
        hibernation: known && caps.SystemS4 && caps.HiberFilePresent,
        can_lock: lock != Ok(Some(1)),
    }
}
fn decide(rule: &Rule, value: Result<Option<u32>, u32>, pc: &Machine) -> State {
    let mut state = State {
        id: rule.id,
        on: match value {
            Ok(Some(value)) => value == rule.on,
            Ok(None) => rule.missing,
            Err(_) => false,
        },
        blocked: value
            .is_err()
            .then_some("Não foi possível ler este valor do Windows"),
    };
    match rule.id {
        HIBERNATION => {
            // The hibernation file is what counts, not only the saved value.
            state.on = pc.hibernation;
            if !pc.can_hibernate {
                state.blocked = Some("Este PC não suporta hibernação");
            }
        }
        FAST_STARTUP | HIBERNATE_BUTTON if !pc.hibernation => {
            state.on = false;
            state.blocked = Some("Precisa da hibernação ligada");
        }
        LOCK_BUTTON if !pc.can_lock => {
            state.on = false;
            state.blocked = Some("O bloqueio do PC está desativado no Windows");
        }
        _ => {}
    }
    state
}
pub fn read() -> Vec<State> {
    let pc = machine();
    RULES
        .iter()
        .map(|rule| {
            let value = read_number(HKEY_LOCAL_MACHINE, rule.key, rule.name);
            decide(rule, value, &pc)
        })
        .collect()
}
fn state(id: &str) -> Option<State> {
    read().into_iter().find(|state| state.id == id)
}

/// Creating or removing the hibernation file needs this right switched on.
fn allow_hibernation_file() -> Result<(), u32> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return Err(GetLastError());
        }
        let mut change = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        change.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
        let found = LookupPrivilegeValueW(
            null(),
            SE_CREATE_PAGEFILE_NAME,
            &mut change.Privileges[0].Luid,
        );
        if found != 0 {
            AdjustTokenPrivileges(token, 0, &change, 0, null_mut(), null_mut());
        }
        // A success that left the right out is reported here as well.
        let error = GetLastError();
        CloseHandle(token);
        if error == 0 { Ok(()) } else { Err(error) }
    }
}
fn set_hibernation(on: bool) -> Result<(), u32> {
    allow_hibernation_file()?;
    let input = u8::from(on);
    let status = unsafe {
        CallNtPowerInformation(
            SystemReserveHiberFile,
            (&input as *const u8).cast(),
            1,
            null_mut(),
            0,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(unsafe { RtlNtStatusToDosError(status) })
    }
}
fn write_rule(id: &str, on: bool) -> Result<(), u32> {
    let rule = RULES.iter().find(|rule| rule.id == id);
    let rule = rule.ok_or(ERROR_INVALID_PARAMETER)?;
    let value = if on { rule.on } else { rule.off };
    write_number(HKEY_LOCAL_MACHINE, rule.key, rule.name, value)
}
fn apply(id: &str, on: bool) -> Result<(), u32> {
    let before = state(id).ok_or(ERROR_INVALID_PARAMETER)?;
    if before.blocked.is_some() {
        return Err(ERROR_NOT_SUPPORTED);
    }
    if id == HIBERNATION {
        set_hibernation(on)?;
    }
    write_rule(id, on)?;
    if id == HIBERNATION && on {
        // Same companion change as the original.
        write_rule(HIBERNATE_BUTTON, true)?;
    }
    if state(id).is_some_and(|now| now.on == on) {
        Ok(())
    } else {
        Err(ERROR_INVALID_DATA)
    }
}
/// The administrator side. Accepts only a known option and on or off.
pub fn elevated(args: &[String]) -> i32 {
    let result = match args {
        [id, value] if value == "on" => apply(id, true),
        [id, value] if value == "off" => apply(id, false),
        _ => Err(ERROR_INVALID_PARAMETER),
    };
    result.map_or_else(|error| error.max(1) as i32, |()| 0)
}

/// Keeps the window painted while the administrator side works.
fn wait(process: HANDLE) -> Result<u32, String> {
    let start = std::time::Instant::now();
    loop {
        let left = 60_000u128.saturating_sub(start.elapsed().as_millis()) as u32;
        match unsafe { MsgWaitForMultipleObjects(1, &process, 0, left, QS_ALLINPUT) } {
            WAIT_OBJECT_0 => {
                let mut code = 1;
                unsafe { GetExitCodeProcess(process, &mut code) };
                return Ok(code);
            }
            1 => unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam as i32);
                        return Err("A janela foi fechada.".into());
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            },
            _ => return Err("O Windows ainda não terminou. Prima F5 daqui a pouco.".into()),
        }
    }
}
/// Starts this program once as administrator. The caller closes the handle.
pub fn start_elevated(window: HWND, args: &str) -> Result<HANDLE, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = wide(exe.to_str().ok_or("Caminho inválido")?);
    let args = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: window,
        lpVerb: w!("runas"),
        lpFile: exe.as_ptr(),
        lpParameters: args.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(match unsafe { GetLastError() } {
            ERROR_CANCELLED => "Autorização recusada. Nada foi alterado.".into(),
            error => format!("Não foi possível pedir a autorização · Windows {error}"),
        });
    }
    if info.hProcess.is_null() {
        return Err("O Windows não confirmou a alteração. Prima F5.".into());
    }
    Ok(info.hProcess)
}
/// Waits for the administrator side and returns its Windows result.
pub fn run_elevated(window: HWND, args: &str) -> Result<u32, String> {
    let process = start_elevated(window, args)?;
    let code = unsafe {
        EnableWindow(window, 0);
        let code = wait(process);
        EnableWindow(window, 1);
        SetForegroundWindow(window);
        CloseHandle(process);
        code?
    };
    Ok(code)
}
/// Asks for administrator rights, changes one option and checks the result.
pub fn change(window: HWND, id: &str, on: bool) -> Result<(), String> {
    let now = state(id).ok_or("Opção desconhecida")?;
    if let Some(reason) = now.blocked {
        return Err(format!("{reason}."));
    }
    if now.on == on {
        return Ok(());
    }
    let word = if on { "on" } else { "off" };
    let code = run_elevated(window, &format!("{ARGUMENT} {id} {word}"))?;
    if code != 0 {
        return Err(format!("A opção não foi alterada · Windows {code}"));
    }
    if state(id).is_some_and(|now| now.on == on) {
        Ok(())
    } else {
        Err("O Windows não manteve a alteração.".into())
    }
}
pub fn done_text(id: &str, title: &str, on: bool) -> String {
    let state = if on { "ligado" } else { "desligado" };
    let note = match (id, on) {
        (HIBERNATION, false) => " O arranque rápido também deixa de funcionar.",
        (HIBERNATION, true) => " A opção Hibernar aparece no menu Iniciar.",
        (FAST_STARTUP, _) => " Aplica-se a partir do próximo encerramento.",
        ("power-throttling", _) => " Pode ser preciso reiniciar o PC.",
        _ => "",
    };
    format!("{title}: {state} e confirmado pelo Windows.{note}")
}

#[cfg(test)]
mod tests {
    use super::*;
    const PC: Machine = Machine {
        can_hibernate: true,
        hibernation: true,
        can_lock: true,
    };
    fn find(id: &str) -> &'static Rule {
        RULES.iter().find(|rule| rule.id == id).unwrap()
    }

    #[test]
    fn each_catalog_switch_has_one_rule() {
        let switches: Vec<_> = crate::catalog::all().iter().filter(|e| e.toggle).collect();
        assert_eq!(switches.len(), RULES.len());
        for entry in switches {
            assert_eq!(RULES.iter().filter(|r| r.id == entry.id).count(), 1);
        }
        assert_eq!(read().len(), RULES.len());
    }
    #[test]
    fn missing_values_follow_what_windows_does() {
        let on = |id| decide(find(id), Ok(None), &PC).on;
        assert!(!on(FAST_STARTUP) && !on(HIBERNATE_BUTTON));
        assert!(on("power-throttling") && on(LOCK_BUTTON) && on("start-power-sleep-option"));
        // The throttling value is reversed: 1 turns it off.
        assert!(!decide(find("power-throttling"), Ok(Some(1)), &PC).on);
        assert!(decide(find("power-throttling"), Ok(Some(0)), &PC).on);
    }
    #[test]
    fn dependent_options_are_blocked() {
        let off = Machine {
            hibernation: false,
            can_lock: false,
            ..PC
        };
        for id in [FAST_STARTUP, HIBERNATE_BUTTON, LOCK_BUTTON] {
            let state = decide(find(id), Ok(Some(1)), &off);
            assert!(!state.on && state.blocked.is_some(), "{id}");
            assert_eq!(decide(find(id), Ok(Some(1)), &PC).blocked, None);
        }
        let state = decide(find(HIBERNATION), Ok(Some(1)), &off);
        assert!(!state.on && state.blocked.is_none());
        assert!(decide(find(FAST_STARTUP), Err(5), &PC).blocked.is_some());
    }
    #[test]
    fn the_administrator_side_refuses_anything_unknown() {
        let run = |args: &[&str]| elevated(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        for args in [
            &[][..],
            &[HIBERNATION],
            &[HIBERNATION, "1"],
            &["other", "on"],
            &[HIBERNATION, "on", "off"],
        ] {
            assert_eq!(run(args), ERROR_INVALID_PARAMETER as i32, "{args:?}");
        }
    }
    #[test]
    fn numbers_are_written_and_read_back() {
        let key = format!(r"Software\WinhanceTest-{}", std::process::id());
        assert_eq!(read_number(HKEY_CURRENT_USER, &key, "A"), Ok(None));
        for value in [1, 0] {
            write_number(HKEY_CURRENT_USER, &key, "A", value).unwrap();
            assert_eq!(read_number(HKEY_CURRENT_USER, &key, "A"), Ok(Some(value)));
        }
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
        assert_eq!(read_number(HKEY_CURRENT_USER, &key, "A"), Ok(None));
    }
}
