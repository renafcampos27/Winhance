//! Apps and Windows features listed by the original Winhance.
//! Regenerate apps.json with extras/export_rust_apps.py.
//! Reading needs no rights. Removals for the whole PC run in a second copy of this
//! program as administrator. Other apps go through winget, which asks by itself.
use crate::tweaks::{self, Value};
use serde::Deserialize;
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use windows::Management::Deployment::{PackageManager, RemovalOptions};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::HSTRING;
use windows_sys::Win32::{
    Foundation::*,
    System::SystemInformation::GetSystemDirectoryW,
    System::Threading::{CREATE_NO_WINDOW, GetExitCodeProcess, INFINITE, WaitForSingleObject},
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const ARGUMENT: &str = "--app";
/// Tells the window that take() has news.
pub const MESSAGE: u32 = WM_APP + 21;
const SERVICING: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Windows,
    Feature,
    Other,
}
#[derive(Deserialize)]
pub struct App {
    pub id: String,
    pub kind: Kind,
    pub group: String,
    pub name: String,
    pub detail: String,
    /// The name that the original looks for in the list of installed programs.
    #[serde(default)]
    registered: String,
    #[serde(default)]
    packages: Vec<String>,
    #[serde(default)]
    winget: Vec<String>,
    store: Option<String>,
    capability: Option<String>,
    #[serde(default)]
    servicing: String,
    feature: Option<String>,
    uninstall_name: Option<String>,
    uninstall_key: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    installer: Option<String>,
    pub site: Option<String>,
    /// Windows offers no way to get it back.
    #[serde(default, rename = "final")]
    pub last: bool,
    #[serde(default)]
    pub reboot: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Task {
    Install,
    Remove,
}

pub fn all() -> &'static [App] {
    static ALL: OnceLock<Vec<App>> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("apps.json")).expect("embedded app list"))
}
pub fn find(id: &str) -> Option<&'static App> {
    all().iter().find(|app| app.id == id)
}

/// What is installed. The last two lists take some seconds and arrive later.
#[derive(Default, Clone)]
pub struct Found {
    /// The quick lists have arrived.
    ready: bool,
    packages: HashSet<String>,
    keys: HashSet<String>,
    visible_keys: HashSet<String>,
    names: HashSet<String>,
    servicing: HashSet<String>,
    paths: HashSet<String>,
    features: Option<HashSet<String>>,
    winget: Option<HashSet<String>>,
}
pub enum Event {
    Local(Found),
    Features(HashSet<String>),
    Winget(HashSet<String>),
    Finished(&'static App, Task, Result<bool, String>),
}

/// Compares with a pattern such as "Opera {version}". Each part in braces is any text,
/// but an identifier such as {7DACF63A-4EE4-4837-9AF9-C65D4509FFB4} is only itself.
fn matches(text: &str, pattern: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('{') else {
        return text == pattern;
    };
    let Some(text) = text.strip_prefix(start) else {
        return false;
    };
    let (gap, rest) = rest.split_once('}').unwrap_or((rest, ""));
    if identifier(gap) {
        let inside = text
            .strip_prefix('{')
            .and_then(|text| text.strip_prefix(gap));
        let after = inside.and_then(|text| text.strip_prefix('}'));
        return after.is_some_and(|text| matches(text, rest));
    }
    let mut ends = text.char_indices().map(|(i, c)| i + c.len_utf8());
    ends.any(|end| matches(&text[end..], rest))
}
fn identifier(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn any_match(list: &HashSet<String>, pattern: &Option<String>) -> bool {
    pattern.as_ref().is_some_and(|pattern| {
        let pattern = pattern.to_lowercase();
        list.iter().any(|text| matches(text, &pattern))
    })
}

impl Found {
    pub fn add(&mut self, event: Event) {
        match event {
            Event::Local(found) => {
                let (features, winget) = (self.features.take(), self.winget.take());
                *self = Self {
                    features,
                    winget,
                    ..found
                };
            }
            Event::Features(list) => self.features = Some(list),
            Event::Winget(list) => self.winget = Some(list),
            Event::Finished(app, task, Ok(_)) => {
                // The full winget list is slow, so note the known change at once.
                note(self.winget.get_or_insert_default(), app, task);
            }
            Event::Finished(..) => {}
        }
    }
    fn package(&self, app: &App) -> bool {
        let mut names = app.packages.iter();
        names.any(|name| self.packages.contains(&name.to_lowercase()))
    }
    /// None while the answer still depends on a list that has not arrived.
    pub fn installed(&self, app: &App) -> Option<bool> {
        if !self.ready {
            return None;
        }
        if let Some(feature) = &app.feature {
            let list = self.features.as_ref()?;
            return Some(list.contains(&feature.to_lowercase()));
        }
        if app.capability.is_some() {
            return Some(self.servicing.contains(&app.servicing));
        }
        if self.package(app) {
            return Some(true);
        }
        let by_key = any_match(&self.keys, &app.uninstall_key);
        let by_name = any_match(&self.names, &app.uninstall_name);
        if app.kind == Kind::Other {
            let name = app.registered.to_lowercase();
            let listed = self.visible_keys.contains(&name) || self.names.contains(&name);
            if listed || by_key || by_name || self.paths.contains(&app.id) {
                return Some(true);
            }
        }
        // winget mixes up some editions. The list of programs then has the last word.
        let fingerprint = app.uninstall_key.is_some() || app.uninstall_name.is_some();
        let store = app.store.iter().filter(|_| app.kind == Kind::Other);
        let ids: Vec<_> = app.winget.iter().chain(store).collect();
        if ids.is_empty() || (app.kind == Kind::Other && fingerprint) {
            return Some(false);
        }
        let list = self.winget.as_ref()?;
        Some(ids.iter().any(|id| list.contains(&id.to_lowercase())))
    }
}

fn local() -> Found {
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let mut found = Found {
        ready: true,
        ..Default::default()
    };
    let packages = || -> windows::core::Result<HashSet<String>> {
        let list = PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())?;
        let name = |p: windows::ApplicationModel::Package| p.Id()?.Name();
        let names = list.into_iter().filter_map(|package| name(package).ok());
        Ok(names.map(|name| name.to_string().to_lowercase()).collect())
    };
    found.packages = packages().unwrap_or_default();
    let uninstall = r"Microsoft\Windows\CurrentVersion\Uninstall";
    for root in [
        r"HKLM\SOFTWARE",
        r"HKLM\SOFTWARE\WOW6432Node",
        r"HKCU\SOFTWARE",
    ] {
        let root = format!(r"{root}\{uninstall}");
        for key in tweaks::subkeys(&root) {
            let path = format!(r"{root}\{key}");
            found.keys.insert(key.to_lowercase());
            if tweaks::value(&path, "SystemComponent") == Some(Value::Number(1)) {
                continue;
            }
            found.visible_keys.insert(key.to_lowercase());
            if let Some(Value::Text(name)) = tweaks::value(&path, "DisplayName")
                && !name.is_empty()
            {
                found.names.insert(name.to_lowercase());
            }
        }
    }
    let wanted: Vec<_> = all()
        .iter()
        .filter(|app| !app.servicing.is_empty())
        .collect();
    for key in tweaks::subkeys(SERVICING) {
        for app in &wanted {
            // 112 is the state of an installed package.
            if key.starts_with(&app.servicing)
                && tweaks::value(&format!(r"{SERVICING}\{key}"), "CurrentState")
                    == Some(Value::Number(112))
            {
                found.servicing.insert(app.servicing.clone());
            }
        }
    }
    for app in all() {
        if app.paths.iter().any(|path| expand(path).exists()) {
            found.paths.insert(app.id.clone());
        }
    }
    found
}
fn expand(path: &str) -> PathBuf {
    let mut parts = path.split('%');
    let mut text = parts.next().unwrap_or_default().to_owned();
    while let (Some(name), Some(rest)) = (parts.next(), parts.next()) {
        text += &std::env::var(name).unwrap_or_default();
        text += rest;
    }
    text.into()
}
fn system_folder() -> PathBuf {
    let mut text = [0u16; 260];
    let length = unsafe { GetSystemDirectoryW(text.as_mut_ptr(), 260) } as usize;
    String::from_utf16_lossy(text.get(..length).unwrap_or_default()).into()
}
fn features() -> HashSet<String> {
    let script = "(Get-CimInstance Win32_OptionalFeature -Filter 'InstallState=1').Name";
    let output = Command::new(system_folder().join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let text = output.map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase());
    let text = text.unwrap_or_default();
    text.lines().map(|line| line.trim().to_owned()).collect()
}
fn winget() -> Option<Command> {
    let path = expand(r"%LOCALAPPDATA%\Microsoft\WindowsApps\winget.exe");
    // The entry is an alias, so ask for the link itself.
    std::fs::symlink_metadata(&path).ok()?;
    let mut command = Command::new(path);
    command.creation_flags(CREATE_NO_WINDOW);
    Some(command)
}
fn winget_list() -> HashSet<String> {
    let name = format!("winhance-apps-{}.json", std::process::id());
    let file = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&file);
    if let Some(mut command) = winget() {
        let command = command.arg("export").arg("-o").arg(&file);
        let _ = command.arg("--disable-interactivity").output();
    }
    let data = std::fs::read(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    let data: serde_json::Value = serde_json::from_slice(&data).unwrap_or_default();
    let sources = data["Sources"].as_array().into_iter().flatten();
    sources
        .flat_map(|source| source["Packages"].as_array().into_iter().flatten())
        .filter_map(|package| package["PackageIdentifier"].as_str())
        .map(str::to_lowercase)
        .collect()
}

/// winget takes many seconds to answer, so its last answer is shown until then.
/// Only names of packages are kept. What a button does never depends on them.
mod cache {
    use super::*;
    fn file() -> Option<PathBuf> {
        let folder = crate::tray::local_app_data().ok()?.join("Winhance/Cache");
        Some(folder.join("AppIds.json"))
    }
    pub fn read() -> Option<HashSet<String>> {
        read_from(&file()?)
    }
    pub fn write(ids: &HashSet<String>) {
        // Checks off screen leave nothing behind.
        if let Some(path) = file().filter(|_| !crate::offscreen()) {
            write_to(&path, ids);
        }
    }
    pub fn read_from(path: &Path) -> Option<HashSet<String>> {
        let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let ids = data["Ids"].as_array()?.iter();
        let ids: HashSet<_> = ids
            .filter_map(|id| id.as_str().map(str::to_lowercase))
            .collect();
        (!ids.is_empty()).then_some(ids)
    }
    pub fn write_to(path: &Path, ids: &HashSet<String>) {
        // An empty list means that winget did not answer.
        if ids.is_empty() {
            return;
        }
        let mut ids: Vec<&String> = ids.iter().collect();
        ids.sort_unstable();
        let bytes = serde_json::json!({ "Ids": ids }).to_string().into_bytes();
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = winhance_power::storage::write_json_atomic(path, None, &bytes, || true);
    }
}

static NEWS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
fn send(window: usize, event: Event) {
    if let Ok(mut news) = NEWS.lock() {
        news.push(event);
    }
    unsafe { PostMessageW(window as HWND, MESSAGE, 0, 0) };
}
pub fn take() -> Vec<Event> {
    NEWS.lock()
        .map_or(vec![], |mut news| std::mem::take(&mut news))
}
/// Starts reading in the background. Results arrive as window messages.
pub fn scan(window: HWND, everything: bool) {
    let window = window as usize;
    std::thread::spawn(move || {
        send(window, Event::Local(local()));
    });
    if everything {
        std::thread::spawn(move || send(window, Event::Features(features())));
        std::thread::spawn(move || {
            if let Some(known) = cache::read() {
                send(window, Event::Winget(known));
            }
            let list = winget_list();
            cache::write(&list);
            send(window, Event::Winget(list));
        });
    }
}

/// What the button of an app can do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// A second copy with administrator rights.
    Admin,
    Winget,
    /// Windows has a page to remove any program.
    Settings,
    Site,
    None,
}
impl App {
    fn source(&self) -> Option<(&str, &str)> {
        let store = self.store.as_deref().map(|id| (id, "msstore"));
        let winget = self.winget.first().map(|id| (&**id, "winget"));
        if self.kind == Kind::Windows {
            store.filter(|_| self.winget.is_empty()).or(winget)
        } else {
            winget.or(store)
        }
    }
    pub fn way(&self, task: Task) -> Way {
        let special = ["windows-app-edge", "windows-app-app-installer"];
        match (task, self.kind) {
            (Task::Install, _) if self.last => Way::None,
            (_, Kind::Feature) => Way::Admin,
            // The original removes these two with long scripts that can break Windows.
            (Task::Remove, Kind::Windows) if special.contains(&&*self.id) => Way::None,
            (Task::Remove, Kind::Windows) if self.winget.is_empty() => Way::Admin,
            _ if self.source().is_some() => Way::Winget,
            (Task::Remove, _) => Way::Settings,
            _ if self.site.is_some() => Way::Site,
            _ => Way::None,
        }
    }
    pub fn question(&self, task: Task) -> String {
        let mut text = match task {
            Task::Install => format!("Instalar {}?", self.name),
            Task::Remove => format!("Remover {}?", self.name),
        };
        let mut add = |line: &str| {
            text += "\n\n";
            text += line;
        };
        match (task, self.way(task)) {
            (Task::Install, Way::Winget) => add(
                "É instalada com o winget. Ao continuar, aceita os termos da aplicação e da origem.",
            ),
            (Task::Remove, Way::Admin) if self.kind == Kind::Windows => add(
                "É removida de todas as contas deste PC, com os dados guardados pela aplicação.",
            ),
            (Task::Remove, Way::Winget) => {
                add("O desinstalador da aplicação pode abrir as suas próprias janelas.")
            }
            _ => {}
        }
        if task == Task::Remove {
            if self.last {
                add("Não pode ser instalada de novo a partir daqui.");
            }
            if self.id == "windows-app-store" {
                add(
                    "Sem a Microsoft Store, o Windows deixa de instalar e atualizar aplicações da loja.",
                );
            }
        }
        if self.reboot {
            add("Pode ser preciso reiniciar o PC.");
        }
        text
    }
}

/// Runs in the background and reports with Event::Finished. True asks for a restart.
pub fn start(window: HWND, app: &'static App, task: Task) -> Result<(), String> {
    let target = window as usize;
    if app.way(task) == Way::Admin {
        let sid = tweaks::user_sid().ok_or("Não foi possível identificar o utilizador")?;
        let word = if task == Task::Install {
            "install"
        } else {
            "remove"
        };
        let args = format!("{ARGUMENT} {word} {} {sid}", app.id);
        let process = crate::system::start_elevated(window, &args)? as usize;
        std::thread::spawn(move || {
            let mut code = 1;
            unsafe {
                WaitForSingleObject(process as HANDLE, INFINITE);
                GetExitCodeProcess(process as HANDLE, &mut code);
                CloseHandle(process as HANDLE);
            }
            finish(target, app, task, admin_result(code));
        });
        return Ok(());
    }
    let mut command =
        winget().ok_or("O winget não está instalado. Instale o Instalador de Aplicações.")?;
    let (id, source) = app.source().ok_or("Esta aplicação não está no winget")?;
    let word = if task == Task::Install {
        "install"
    } else {
        "uninstall"
    };
    command.args([word, "--id", id, "--exact", "--source", source, "--silent"]);
    command.args(["--accept-source-agreements", "--disable-interactivity"]);
    if task == Task::Install {
        command.arg("--accept-package-agreements");
        if let Some(options) = &app.installer {
            command.args(["--override", options]);
        }
    }
    std::thread::spawn(move || {
        let code = command
            .output()
            .map(|output| output.status.code().unwrap_or(1));
        let result = match code {
            Ok(code) => winget_result(code as u32),
            Err(error) => Err(error.to_string()),
        };
        finish(target, app, task, result);
    });
    Ok(())
}
/// Reads Windows again first, so the window can compare it with the result.
fn finish(window: usize, app: &'static App, task: Task, result: Result<bool, String>) {
    send(window, Event::Local(local()));
    if app.feature.is_some() {
        send(window, Event::Features(features()));
    }
    if result.is_ok()
        && let Some(mut known) = cache::read()
    {
        note(&mut known, app, task);
        cache::write(&known);
    }
    send(window, Event::Finished(app, task, result));
}
/// What an installation or a removal changes in the list of winget.
fn note(list: &mut HashSet<String>, app: &App, task: Task) {
    for id in app.winget.iter().chain(&app.store) {
        match task {
            Task::Install => list.insert(id.to_lowercase()),
            Task::Remove => list.remove(&id.to_lowercase()),
        };
    }
}
fn admin_result(code: u32) -> Result<bool, String> {
    match code {
        0 => Ok(false),
        ERROR_SUCCESS_REBOOT_REQUIRED => Ok(true),
        ERROR_NOT_FOUND => Err("O Windows não encontrou este componente".into()),
        code if code > 0xFFFF => Err(format!("Windows 0x{code:08X}")),
        code => Err(format!("Windows {code}")),
    }
}
fn winget_result(code: u32) -> Result<bool, String> {
    Err(match code {
        0 => return Ok(false),
        0x8A15_0109 => return Ok(true),
        0x8A15_010A => "Reinicie o PC e tente de novo".into(),
        0x8A15_0014 => "O winget não encontrou esta aplicação".into(),
        0x8A15_002B | 0x8A15_010D => "Já está instalada e atualizada".into(),
        0x8A15_0101 => "A aplicação está aberta. Feche-a e tente de novo".into(),
        0x8A15_010C => "A instalação foi cancelada".into(),
        code => format!("winget 0x{code:08X}"),
    })
}

/// The administrator side: install or remove, an app from the list, the person.
pub fn elevated(args: &[String]) -> i32 {
    let result = match args {
        [word, id, sid] => match (word.as_str(), find(id)) {
            ("install", Some(app)) if app.way(Task::Install) == Way::Admin => {
                servicing(app, Task::Install)
            }
            ("remove", Some(app)) if app.way(Task::Remove) == Way::Admin => match app.kind {
                Kind::Feature => servicing(app, Task::Remove),
                _ => remove_package(app, sid),
            },
            _ => Err(ERROR_INVALID_PARAMETER),
        },
        _ => Err(ERROR_INVALID_PARAMETER),
    };
    result.map_or_else(|error| error.max(1) as i32, |()| 0)
}
fn servicing(app: &App, task: Task) -> Result<(), u32> {
    let run = |args: &[&str]| {
        Command::new(system_folder().join("dism.exe"))
            .args(["/English", "/Online"])
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| e.raw_os_error().unwrap_or(1) as u32)
    };
    let output = if let Some(feature) = &app.feature {
        let name = format!("/FeatureName:{feature}");
        match task {
            Task::Install => run(&["/Enable-Feature", &name, "/All", "/NoRestart", "/Quiet"])?,
            Task::Remove => run(&["/Disable-Feature", &name, "/NoRestart", "/Quiet"])?,
        }
    } else {
        let wanted = app.capability.as_ref().ok_or(ERROR_INVALID_PARAMETER)?;
        let list = run(&["/Get-Capabilities", "/Format:List"])?;
        let list = String::from_utf8_lossy(&list.stdout).into_owned();
        let name = capability(&list, wanted).ok_or(ERROR_NOT_FOUND)?;
        let name = format!("/CapabilityName:{name}");
        let word = match task {
            Task::Install => "/Add-Capability",
            Task::Remove => "/Remove-Capability",
        };
        run(&[word, &name, "/NoRestart", "/Quiet"])?
    };
    match output.status.code().unwrap_or(1) as u32 {
        0 => Ok(()),
        code => Err(code),
    }
}
/// The full name has a language and a version that change with Windows.
fn capability<'a>(list: &'a str, wanted: &str) -> Option<&'a str> {
    let start = format!("{wanted}~");
    list.lines()
        .filter_map(|line| Some(line.split_once(" : ")?.1.trim()))
        .find(|name| name.starts_with(&start))
}
fn remove_package(app: &App, sid: &str) -> Result<(), u32> {
    let run = || -> windows::core::Result<bool> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        let manager = PackageManager::new()?;
        let wanted = |package: &windows::ApplicationModel::Package| -> bool {
            let name = package.Id().and_then(|id| id.Name());
            let name = name.map(|name| name.to_string());
            name.is_ok_and(|name| app.packages.iter().any(|p| p.eq_ignore_ascii_case(&name)))
        };
        // New accounts would get it again if it stayed provisioned.
        let mut found = false;
        for package in manager
            .FindProvisionedPackages()?
            .into_iter()
            .filter(wanted)
        {
            found = true;
            let family = package.Id()?.FamilyName()?;
            let result = manager
                .DeprovisionPackageForAllUsersAsync(&family)?
                .join()?;
            result.ExtendedErrorCode()?.ok()?;
        }
        for package in manager.FindPackages()?.into_iter().filter(wanted) {
            found = true;
            let name = package.Id()?.FullName()?;
            let options = RemovalOptions::RemoveForAllUsers;
            let result = manager
                .RemovePackageWithOptionsAsync(&name, options)?
                .join()?;
            result.ExtendedErrorCode()?.ok()?;
        }
        Ok(found)
    };
    match run() {
        Ok(true) => {}
        Ok(false) => return Err(ERROR_NOT_FOUND),
        Err(error) => return Err(error.code().0 as u32),
    }
    let game_bar = [
        "windows-app-xbox",
        "windows-app-xbox-game-bar",
        "windows-app-xbox-game-bar-plugin",
    ];
    if game_bar.contains(&&*app.id) {
        tweaks::quiet_game_bar(sid)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str) -> &'static App {
        find(id).unwrap()
    }
    fn set(list: &[&str]) -> HashSet<String> {
        list.iter().map(|text| text.to_lowercase()).collect()
    }

    #[test]
    fn the_list_is_consistent() {
        let ids: HashSet<_> = all().iter().map(|app| &app.id).collect();
        assert_eq!((ids.len(), all().len()), (265, 265));
        for app in all() {
            assert!(!app.name.is_empty() && !app.detail.is_empty() && !app.group.is_empty());
            let detectable = app.kind == Kind::Other
                || !app.packages.is_empty()
                || app.feature.is_some()
                || !app.servicing.is_empty();
            assert!(detectable, "{}", app.id);
            assert_eq!(app.servicing.is_empty(), app.capability.is_none());
            if !app.last {
                assert_ne!(app.way(Task::Install), Way::None, "{}", app.id);
            }
            for id in app.winget.iter().chain(&app.store) {
                let plain = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
                assert!(id.chars().all(plain) && !id.starts_with('-'), "{id}");
            }
        }
        assert_eq!(app("windows-app-edge").way(Task::Remove), Way::None);
        assert_eq!(app("windows-app-onedrive").way(Task::Remove), Way::Winget);
        assert_eq!(app("windows-app-calculator").way(Task::Remove), Way::Admin);
        assert_eq!(app("external-app-sniffnet").way(Task::Install), Way::Site);
    }
    #[test]
    fn patterns_need_text_in_each_gap() {
        assert!(matches("opera 120.1", "opera {version}"));
        assert!(!matches("opera ", "opera {version}"));
        assert!(!matches("opera gx 1", "opera {version} x"));
        assert!(matches(
            "waterfox (x64 pt-pt)",
            "waterfox ({arch} {locale})"
        ));
        assert!(matches("7-zip", "7-zip") && !matches("7-zip 2", "7-zip"));
    }
    #[test]
    fn an_identifier_in_braces_is_not_a_gap() {
        let own = "{7dacf63a-4ee4-4837-9af9-c65d4509ffb4}_is1";
        assert!(matches(own, own));
        for other in [
            "hwinfo_is1",
            "{4bfab06c-59ec-499f-9a07-67cd335ca9e0}_is1",
            "_is1",
        ] {
            assert!(!matches(other, own), "{other}");
        }
        assert!(identifier("7dacf63a-4ee4-4837-9af9-c65d4509ffb4"));
        assert!(!identifier("version") && !identifier("arch") && !identifier(""));
        // The programs of other people that looked like these three.
        let mut found = Found {
            ready: true,
            ..Default::default()
        };
        found.keys = set(&["HWiNFO64_is1", "{4bfab06c-59ec-499f-9a07-67cd335ca9e0}_is1"]);
        found.names = set(&[
            "Python 3.14.10 (64-bit)",
            "Python 3.15.2",
            "Python Launcher",
        ]);
        found.winget = Some(HashSet::new());
        for id in [
            "external-app-pdfgear",
            "external-app-revo-uninstaller",
            "external-app-python313",
        ] {
            assert_eq!(found.installed(app(id)), Some(false), "{id}");
        }
        // And each of them when it really is there.
        found.keys = set(&["{7DACF63A-4EE4-4837-9AF9-C65D4509FFB4}_is1"]);
        found.names = set(&["Python 3.13.2 (64-bit)"]);
        assert_eq!(found.installed(app("external-app-pdfgear")), Some(true));
        assert_eq!(found.installed(app("external-app-python313")), Some(true));
        assert_eq!(
            found.installed(app("external-app-revo-uninstaller")),
            Some(false)
        );
    }
    #[test]
    fn no_pattern_matches_every_program() {
        // A name that no list can know stands for the programs of other people.
        let strange = [
            "qzx 1.0 (x64)",
            "{00000000-0000-0000-0000-000000000001}_is1",
            "qzx_is1",
        ];
        for app in all() {
            for pattern in [&app.uninstall_key, &app.uninstall_name]
                .into_iter()
                .flatten()
            {
                let pattern = pattern.to_lowercase();
                assert!(
                    !strange.iter().any(|name| matches(name, &pattern)),
                    "{}",
                    app.name
                );
            }
        }
    }
    #[test]
    fn the_last_answer_of_winget_is_kept_and_follows_changes() {
        let folder = std::env::temp_dir().join(format!("winhance-ids-{}", std::process::id()));
        let path = folder.join("Cache/AppIds.json");
        assert_eq!(cache::read_from(&path), None);
        let mut ids = set(&["Brave.Brave", "VideoLAN.VLC"]);
        cache::write_to(&path, &ids);
        assert_eq!(cache::read_from(&path).as_ref(), Some(&ids));
        // winget without an answer does not erase what was known.
        cache::write_to(&path, &HashSet::new());
        assert_eq!(cache::read_from(&path).as_ref(), Some(&ids));
        note(&mut ids, app("external-app-vlc"), Task::Remove);
        assert_eq!(ids, set(&["Brave.Brave"]));
        note(&mut ids, app("external-app-vlc"), Task::Install);
        assert!(ids.contains("videolan.vlc"));
        for broken in ["", "[]", "{\"Ids\":5}", "{\"Ids\":[]}"] {
            std::fs::write(&path, broken).unwrap();
            assert_eq!(cache::read_from(&path), None, "{broken}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn detection_waits_only_when_it_must() {
        let ready = || Found {
            ready: true,
            ..Default::default()
        };
        assert_eq!(Found::default().installed(app("external-app-vlc")), None);
        let mut found = ready();
        let (vlc, wsl) = (app("external-app-vlc"), app("feature-wsl"));
        assert_eq!(found.installed(vlc), None);
        assert_eq!(found.installed(wsl), None);
        assert_eq!(found.installed(app("windows-app-calculator")), Some(false));
        assert_eq!(found.installed(app("windows-app-edge")), None);
        found.names = set(&["VLC media player"]);
        assert_eq!(found.installed(vlc), Some(true));
        found.add(Event::Features(set(&["Microsoft-Windows-Subsystem-Linux"])));
        found.add(Event::Winget(set(&["Brave.Brave"])));
        found.add(Event::Local(ready()));
        assert_eq!(found.installed(wsl), Some(true));
        assert_eq!(found.installed(vlc), Some(false));
        assert_eq!(
            found.installed(app("capability-openssh-server")),
            Some(false)
        );
        found.add(Event::Finished(vlc, Task::Install, Ok(false)));
        assert_eq!(found.installed(vlc), Some(vlc.uninstall_name.is_none()));
    }
    #[test]
    fn capability_names_are_found_with_their_version() {
        let list = "Capability Identity : App.StepsRecorder~~~~0.0.1.0\r\nState : Installed\r\n\r\nCapability Identity : OpenSSH.Server~~~~0.0.1.0\r\nState : Not Present\r\n";
        assert_eq!(
            capability(list, "OpenSSH.Server"),
            Some("OpenSSH.Server~~~~0.0.1.0")
        );
        assert_eq!(capability(list, "OpenSSH"), None);
    }
    #[test]
    fn the_administrator_side_refuses_anything_unknown() {
        let run = |args: &[&str]| elevated(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        for args in [
            &[][..],
            &["remove", "windows-app-calculator"],
            &["remove", "other", "S-1"],
            &["remove", "windows-app-edge", "S-1"],
            &["remove", "external-app-vlc", "S-1"],
            &["install", "windows-app-calculator", "S-1"],
            &["erase", "feature-wsl", "S-1"],
        ] {
            assert_eq!(run(args), ERROR_INVALID_PARAMETER as i32, "{args:?}");
        }
    }
    /// Prints what this PC has, to compare with the original.
    #[test]
    #[ignore = "only for a comparison by hand"]
    fn print_apps() {
        let start = std::time::Instant::now();
        let mut found = local();
        println!("LOCAL {} ms", start.elapsed().as_millis());
        std::thread::scope(|scope| {
            let list = scope.spawn(winget_list);
            found.add(Event::Features(features()));
            found.add(Event::Winget(list.join().unwrap()));
        });
        for app in all() {
            println!("APP {} {}", app.id, u8::from(found.installed(app).unwrap()));
        }
    }
}
