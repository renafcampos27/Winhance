//! Privacy, System and Customize options taken from the original Winhance.
//! Regenerate tweaks.json with extras/export_rust_options.py.
//! Each state is a list of registry steps. Steps outside the user's own keys run
//! in a second copy of this program that has administrator rights.
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::ConvertSidToStringSidW, *},
    System::{
        Diagnostics::ToolHelp::*, Registry::*, SystemInformation::GetWindowsDirectoryW,
        Threading::*,
    },
    UI::WindowsAndMessaging::*,
};

pub const ARGUMENT: &str = "--option";
/// The user turned promotional content on or off as a whole.
const MASTER: &str = "privacy-ads-promotional-master";
/// The policy is spread over many values, so the original looks at a few of them.
const UPDATES: &str = "updates-policy-mode";
const UPDATE_KEY: &str = r"HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings";
const TRAY_ICONS: &str = "taskbar-system-tray-icons-11";
const TRAY_KEY: &str = r"HKCU\Control Panel\NotifyIconSettings";

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(u32),
    Text(String),
    Bytes { hex: String },
}
impl Value {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.eq_ignore_ascii_case(b),
            (Self::Bytes { hex: a }, Self::Bytes { hex: b }) => a.eq_ignore_ascii_case(b),
            _ => self == other,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Do {
    Set,
    Delete,
    Make,
    Remove,
    Bit,
    Byte,
    /// The same value in every subkey.
    Each,
    /// Deletes the value in every subkey.
    Drop,
    /// One part of a text such as A=1;B=0;
    Part,
    /// Turns a scheduled task on or off.
    Task,
    /// Gives a service that is turned off its usual start type again.
    Wake,
    /// Writes the transparent shortcut icon to the Windows folder.
    Icon,
}
#[derive(Deserialize)]
struct Step {
    #[serde(rename = "do")]
    action: Do,
    #[serde(rename = "k")]
    key: String,
    #[serde(rename = "n", default)]
    name: String,
    #[serde(rename = "v")]
    value: Option<Value>,
    #[serde(rename = "t")]
    kind: Option<u32>,
    #[serde(rename = "i", default)]
    index: usize,
    #[serde(rename = "m", default)]
    mask: u8,
    #[serde(rename = "p", default)]
    part: String,
}
#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    name: String,
    steps: Vec<Step>,
    /// Shown before this state is chosen.
    warn: Option<String>,
    #[serde(rename = "match")]
    wanted: Option<HashMap<String, Option<Value>>>,
}
#[derive(Deserialize)]
struct Read {
    #[serde(rename = "k", default)]
    key: String,
    /// Without a name the existence of the key is what counts.
    #[serde(rename = "n")]
    name: Option<String>,
    on: Option<Vec<Option<Value>>>,
    off: Option<Vec<Option<Value>>>,
    default: Option<Value>,
    #[serde(rename = "i")]
    index: Option<usize>,
    #[serde(rename = "m")]
    mask: Option<u8>,
    #[serde(rename = "p")]
    part: Option<String>,
    /// Every subkey has to agree.
    #[serde(default)]
    each: bool,
    #[serde(default)]
    task: String,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Privacy,
    Games,
    Services,
    Tasks,
    Effects,
    Updates,
    Sound,
    Notices,
    Explorer,
    Taskbar,
    Start,
    Theme,
}
#[derive(Deserialize)]
pub struct Tweak {
    pub id: String,
    pub page: Place,
    pub group: String,
    pub title: String,
    pub detail: String,
    pub toggle: bool,
    pub choice: bool,
    pub recommended: Option<usize>,
    pub default: Option<usize>,
    states: Vec<Choice>,
    reads: Vec<Read>,
    #[serde(default)]
    needs: Vec<(String, usize)>,
    /// Options that the original also turns on.
    #[serde(default)]
    also: Vec<(String, usize)>,
    /// Options that change first, such as the preset this one no longer follows.
    #[serde(default)]
    before: Vec<(String, usize)>,
    #[serde(default)]
    presets: Vec<Vec<(String, usize)>>,
    #[serde(default)]
    loose: bool,
    #[serde(default)]
    restart: String,
    #[serde(default)]
    reboot: bool,
    #[serde(default)]
    builds: Vec<(u32, u32)>,
    #[serde(default)]
    revision: u32,
    /// Name of the rule that this Windows has to know, such as WindowsAI\\DisableClickToDo.
    #[serde(default)]
    rule: String,
    /// The option only matters while this program is installed.
    #[serde(default)]
    app: String,
}

fn everything() -> &'static [Tweak] {
    static ALL: OnceLock<Vec<Tweak>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("tweaks.json")).expect("embedded option list")
    })
}
/// Only the options that exist in this version of Windows.
fn known() -> &'static [&'static Tweak] {
    static HERE: OnceLock<Vec<&'static Tweak>> = OnceLock::new();
    HERE.get_or_init(|| {
        let (build, revision) = version();
        let fits = |t: &&Tweak| t.fits(build, revision) && t.ruled() && t.present();
        everything().iter().filter(fits).collect()
    })
}
/// The options to show: those of programs that are not installed are left out.
pub fn all() -> &'static [&'static Tweak] {
    static SHOWN: OnceLock<Vec<&'static Tweak>> = OnceLock::new();
    SHOWN.get_or_init(|| {
        let programs: HashMap<&str, bool> = PROGRAMS.map(|app| (app, installed(app))).into();
        let shown = |t: &&&Tweak| programs.get(&*t.app).is_none_or(|here| *here);
        known().iter().filter(shown).copied().collect()
    })
}
/// The administrator side may run as somebody else, who has other programs.
pub fn find(id: &str) -> Option<&'static Tweak> {
    known().iter().find(|tweak| tweak.id == id).copied()
}
const PROGRAMS: [&str; 3] = ["edge", "onedrive", "paint"];
fn installed(app: &str) -> bool {
    let file = |root: &str, path: &str| {
        std::env::var_os(root).is_some_and(|root| std::path::Path::new(&root).join(path).exists())
    };
    match app {
        "edge" => {
            let path = r"Microsoft\Edge\Application\msedge.exe";
            file("ProgramFiles(x86)", path) || file("ProgramFiles", path)
        }
        "onedrive" => {
            file("LOCALAPPDATA", r"Microsoft\OneDrive\OneDrive.exe")
                || file("ProgramFiles", r"Microsoft OneDrive\OneDrive.exe")
                || file("ProgramFiles(x86)", r"Microsoft OneDrive\OneDrive.exe")
        }
        "paint" => {
            let packages = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
            let paint = |name: &String| name.starts_with("Microsoft.Paint_");
            Hive::User.subkeys(packages).iter().any(paint)
        }
        _ => true,
    }
}
fn version() -> (u32, u32) {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let real = Hive::User;
    let build = match real.value(key, "CurrentBuildNumber") {
        Some(Value::Text(text)) => text.parse().unwrap_or(0),
        _ => 0,
    };
    let revision = match real.value(key, "UBR") {
        Some(Value::Number(n)) => n,
        _ => 0,
    };
    (build, revision)
}

impl Tweak {
    fn fits(&self, build: u32, revision: u32) -> bool {
        self.builds.is_empty()
            || self.builds.iter().any(|(low, high)| {
                (*low..=*high).contains(&build) && (build > *low || revision >= self.revision)
            })
    }
    /// Windows keeps the list of every rule that it obeys.
    fn ruled(&self) -> bool {
        let list = r"HKLM\SOFTWARE\Microsoft\PolicyManager\default";
        self.rule.is_empty() || Hive::User.exists(&format!(r"{list}\{}", self.rule))
    }
    /// Services, tasks and devices that this PC does not have are left out.
    fn present(&self) -> bool {
        let mut parts = self.reads.iter().filter_map(|read| {
            if !read.task.is_empty() {
                return Some(crate::tasks::exists(&read.task));
            }
            if read.each {
                return Some(!Hive::User.subkeys(&read.key).is_empty());
            }
            service(&read.key).map(|_| Hive::User.exists(&read.key))
        });
        parts
            .next()
            .is_none_or(|first| first || parts.any(|part| part))
    }
    pub fn warning(&self, state: usize) -> Option<&str> {
        self.states.get(state)?.warn.as_deref()
    }
    /// A list with the start types of a service. The first one turns it off.
    fn service(&self) -> bool {
        !self.toggle && self.reads.iter().any(|read| service(&read.key).is_some())
    }
    pub fn tasks(&self) -> bool {
        self.reads.iter().any(|read| !read.task.is_empty())
    }
    /// Names of the states of a list option. An empty state cannot be chosen.
    pub fn names(&self) -> impl Iterator<Item = (usize, &str)> {
        let real = |(_, state): &(usize, &Choice)| !state.steps.is_empty();
        let states = self.states.iter().enumerate();
        states.filter(real).map(|(i, state)| match i {
            _ if !self.toggle => (i, &*state.name),
            0 => (i, "Desligado"),
            _ => (i, "Ligado"),
        })
    }
    pub fn state_name(&self, state: Option<usize>) -> &str {
        match state {
            Some(0) if self.toggle => "Desligado",
            Some(1) if self.toggle => "Ligado",
            Some(state) => &self.states[state].name,
            None if self.tasks() => "Desconhecido",
            None => "Personalizado",
        }
    }
    pub fn admin(&self) -> bool {
        let mut steps = self.states.iter().flat_map(|state| &state.steps);
        steps.any(|step| step.admin())
    }
    /// The artificial intelligence options have a tab of their own.
    pub fn intelligence(&self) -> bool {
        self.group.starts_with("IA") || self.group.contains(" IA")
    }
}
impl Step {
    fn admin(&self) -> bool {
        let key = self.key.to_ascii_lowercase();
        self.action == Do::Icon
            || !key.starts_with(r"hkcu\")
            || key.starts_with(r"hkcu\software\policies\")
            || key.contains(r"\currentversion\policies\")
    }
}

/// The name of the service that a key belongs to, if it is the key of one.
fn service(key: &str) -> Option<&str> {
    let start = r"hklm\system\currentcontrolset\services\";
    let same = key.get(..start.len())?.eq_ignore_ascii_case(start);
    key.get(start.len()..)
        .filter(|name| same && !name.is_empty() && !name.contains('\\'))
}
/// Keeps the other parts of a text such as A=1;B=0;
fn with_part(text: &str, name: &str, value: &str) -> String {
    let mut parts: Vec<(&str, &str)> = text.split(';').filter_map(|p| p.split_once('=')).collect();
    match parts.iter_mut().find(|p| p.0.eq_ignore_ascii_case(name)) {
        Some(part) => part.1 = value,
        None => parts.push((name, value)),
    }
    parts
        .iter()
        .map(|(name, value)| format!("{name}={value};"))
        .collect()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn check(status: u32) -> Result<(), u32> {
    if status == 0 { Ok(()) } else { Err(status) }
}

fn missing(error: u32) -> bool {
    matches!(error, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}

/// Where the short key names lead.
#[derive(Clone)]
enum Hive {
    /// The keys of this process.
    User,
    /// Administrator side: HKCU still means the person who asked.
    Other(String),
    /// Every key below one test key.
    #[cfg(test)]
    Sandbox(String),
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}
impl Hive {
    fn place(&self, key: &str, write: bool) -> (HKEY, String) {
        #[cfg(test)]
        if let Self::Sandbox(root) = self {
            return (HKEY_CURRENT_USER, format!(r"{root}\{key}"));
        }
        let (hive, rest) = key.split_once('\\').unwrap_or((key, ""));
        match (hive, self) {
            ("HKCU", Self::Other(sid)) => (HKEY_USERS, format!(r"{sid}\{rest}")),
            ("HKCU", _) => (HKEY_CURRENT_USER, rest.into()),
            ("HKCR", _) if !write => (HKEY_CLASSES_ROOT, rest.into()),
            ("HKCR", _) => (HKEY_LOCAL_MACHINE, format!(r"SOFTWARE\Classes\{rest}")),
            _ => (HKEY_LOCAL_MACHINE, rest.into()),
        }
    }
    fn open(&self, key: &str, access: u32) -> Result<Key, u32> {
        let (root, path) = self.place(key, access != KEY_READ);
        let mut handle = null_mut();
        check(unsafe { RegOpenKeyExW(root, wide(&path).as_ptr(), 0, access, &mut handle) })?;
        Ok(Key(handle))
    }
    fn make(&self, key: &str) -> Result<Key, u32> {
        let (root, path) = self.place(key, true);
        let mut handle = null_mut();
        check(unsafe {
            RegCreateKeyExW(
                root,
                wide(&path).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE,
                null(),
                &mut handle,
                null_mut(),
            )
        })?;
        Ok(Key(handle))
    }
    fn exists(&self, key: &str) -> bool {
        self.open(key, KEY_READ).is_ok()
    }
    fn value(&self, key: &str, name: &str) -> Option<Value> {
        let (kind, bytes) = self.open(key, KEY_READ).ok()?.raw(name)?;
        Some(match kind {
            REG_DWORD if bytes.len() == 4 => {
                Value::Number(u32::from_le_bytes(bytes.try_into().ok()?))
            }
            REG_SZ | REG_EXPAND_SZ => {
                let text: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                let text = String::from_utf16_lossy(&text);
                Value::Text(text.trim_end_matches('\0').into())
            }
            _ => Value::Bytes { hex: hex(&bytes) },
        })
    }
    fn bytes(&self, key: &str, name: &str) -> Option<Vec<u8>> {
        let (kind, bytes) = self.open(key, KEY_READ).ok()?.raw(name)?;
        (kind == REG_BINARY).then_some(bytes)
    }
    fn write(&self, key: &str, name: &str, kind: u32, bytes: &[u8]) -> Result<(), u32> {
        let handle = self.make(key)?;
        check(unsafe {
            RegSetValueExW(
                handle.0,
                wide(name).as_ptr(),
                0,
                kind,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        })?;
        match handle.raw(name) {
            Some((now, data)) if now == kind && data == bytes => Ok(()),
            _ => Err(ERROR_INVALID_DATA),
        }
    }
    fn subkeys(&self, key: &str) -> Vec<String> {
        let Ok(handle) = self.open(key, KEY_READ) else {
            return vec![];
        };
        let mut names = Vec::new();
        loop {
            let mut name = [0u16; 256];
            let mut length = 256;
            let status = unsafe {
                RegEnumKeyExW(
                    handle.0,
                    names.len() as u32,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != 0 {
                return names;
            }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
    }
    fn run(&self, step: &Step) -> Result<(), u32> {
        let (key, name) = (&*step.key, &*step.name);
        match step.action {
            Do::Make => self.make(key).map(|_| ()),
            Do::Remove => {
                // Short paths would take whole areas of the registry with them.
                if key.split('\\').count() < 4 {
                    return Err(ERROR_INVALID_PARAMETER);
                }
                let (root, path) = self.place(key, true);
                match check(unsafe { RegDeleteTreeW(root, wide(&path).as_ptr()) }) {
                    Err(error) if !missing(error) => Err(error),
                    _ => Ok(()),
                }
            }
            Do::Delete => self.delete(key, name),
            // Never invents a service that this PC does not have.
            Do::Set if service(key).is_some() && !self.exists(key) => Ok(()),
            Do::Set => self.set(key, step),
            Do::Drop => {
                for child in self.subkeys(key) {
                    self.delete(&format!(r"{key}\{child}"), name)?;
                }
                Ok(())
            }
            Do::Part => {
                let Some(Value::Text(value)) = &step.value else {
                    return Err(ERROR_INVALID_PARAMETER);
                };
                let old = match self.value(key, name) {
                    Some(Value::Text(text)) => text,
                    _ => String::new(),
                };
                self.text(key, name, &with_part(&old, &step.part, value))
            }
            Do::Task | Do::Wake => {
                let Some(Value::Number(value)) = step.value else {
                    return Err(ERROR_INVALID_PARAMETER);
                };
                #[cfg(test)]
                if let Self::Sandbox(_) = self {
                    return self.write(key, "Test", REG_DWORD, &value.to_le_bytes());
                }
                if step.action == Do::Task {
                    crate::tasks::enable(key, value == 1)
                } else {
                    crate::tasks::wake_service(key, value)
                }
            }
            Do::Each => {
                for child in self.subkeys(key) {
                    self.set(&format!(r"{key}\{child}"), step)?;
                }
                Ok(())
            }
            Do::Bit | Do::Byte => {
                let mut bytes = self.bytes(key, name).unwrap_or_else(|| vec![0; 12]);
                if bytes.len() <= step.index {
                    bytes.resize(step.index + 1, 0);
                }
                let Some(Value::Number(value)) = step.value else {
                    return Err(ERROR_INVALID_PARAMETER);
                };
                let byte = &mut bytes[step.index];
                *byte = match (step.action, value) {
                    (Do::Byte, value) => value as u8,
                    (_, 0) => *byte & !step.mask,
                    _ => *byte | step.mask,
                };
                self.write(key, name, REG_BINARY, &bytes)
            }
            Do::Icon => self.icon(),
        }
    }
    fn delete(&self, key: &str, name: &str) -> Result<(), u32> {
        let handle = match self.open(key, KEY_READ | KEY_SET_VALUE) {
            Err(error) if missing(error) => return Ok(()),
            other => other?,
        };
        match check(unsafe { RegDeleteValueW(handle.0, wide(name).as_ptr()) }) {
            Err(error) if !missing(error) => Err(error),
            _ => Ok(()),
        }
    }
    fn text(&self, key: &str, name: &str, value: &str) -> Result<(), u32> {
        let bytes: Vec<u8> = wide(value).iter().flat_map(|c| c.to_le_bytes()).collect();
        self.write(key, name, REG_SZ, &bytes)
    }
    fn set(&self, key: &str, step: &Step) -> Result<(), u32> {
        let (kind, bytes) = match step.value.as_ref().ok_or(ERROR_INVALID_PARAMETER)? {
            Value::Number(n) => (REG_DWORD, n.to_le_bytes().to_vec()),
            Value::Text(text) => (
                REG_SZ,
                wide(text).iter().flat_map(|c| c.to_le_bytes()).collect(),
            ),
            Value::Bytes { hex } => (REG_BINARY, unhex(hex).ok_or(ERROR_INVALID_DATA)?),
        };
        self.write(key, &step.name, step.kind.unwrap_or(kind), &bytes)
    }
    fn icon(&self) -> Result<(), u32> {
        #[cfg(test)]
        if let Self::Sandbox(_) = self {
            return Ok(());
        }
        let mut folder = [0u16; 260];
        let length = unsafe { GetWindowsDirectoryW(folder.as_mut_ptr(), 260) } as usize;
        let folder = String::from_utf16_lossy(folder.get(..length).unwrap_or_default());
        let path = std::path::Path::new(&folder).join("blank.ico");
        if folder.is_empty() || path.exists() {
            return Ok(());
        }
        std::fs::write(path, include_bytes!("blank.ico"))
            .map_err(|e| e.raw_os_error().unwrap_or(1) as u32)
    }
}
impl Key {
    fn raw(&self, name: &str) -> Option<(u32, Vec<u8>)> {
        self.try_raw(name).ok()
    }
    fn try_raw(&self, name: &str) -> Result<RegistryValue, u32> {
        let name = wide(name);
        let (mut kind, mut size) = (0, 0);
        let read = |kind: &mut u32, data: *mut u8, size: &mut u32| unsafe {
            RegQueryValueExW(self.0, name.as_ptr(), null(), kind, data, size)
        };
        check(read(&mut kind, null_mut(), &mut size))?;
        let mut bytes = vec![0; size as usize];
        check(read(&mut kind, bytes.as_mut_ptr(), &mut size))?;
        bytes.truncate(size as usize);
        Ok((kind, bytes))
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}
fn unhex(text: &str) -> Option<Vec<u8>> {
    let pairs = (0..text.len()).step_by(2);
    pairs
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// A value as the original compares it.
enum Now {
    Exists(bool),
    Bit(bool),
    Value(Value),
}
impl Now {
    fn is(&self, wanted: &Value) -> bool {
        match (self, wanted) {
            (Self::Exists(on) | Self::Bit(on), Value::Number(n)) => u32::from(*on) == *n,
            (Self::Value(now), wanted) => now.same(wanted),
            _ => false,
        }
    }
}
impl Read {
    fn now(&self, hive: &Hive) -> Option<Now> {
        let Some(name) = &self.name else {
            return Some(Now::Exists(hive.exists(&self.key)));
        };
        if let Some(part) = &self.part {
            let text = match hive.value(&self.key, name) {
                Some(Value::Text(text)) => text,
                _ => String::new(),
            };
            let mut parts = text.split(';').filter_map(|p| p.split_once('='));
            let found = parts.find(|p| p.0.eq_ignore_ascii_case(part));
            let found = found.map(|p| Value::Text(p.1.into()));
            return found.or_else(|| self.default.clone()).map(Now::Value);
        }
        let Some(index) = self.index else {
            return hive.value(&self.key, name).map(Now::Value);
        };
        let byte = *hive.bytes(&self.key, name)?.get(index)?;
        Some(match self.mask {
            Some(mask) => Now::Bit(byte & mask == mask),
            None => Now::Value(Value::Number(byte.into())),
        })
    }
    fn on(&self, now: Option<&Now>) -> bool {
        let has = |list: &Option<Vec<Option<Value>>>, now: &Now| {
            let list = list.iter().flatten().flatten();
            list.into_iter().any(|wanted| now.is(wanted))
        };
        let null = |list: &Option<Vec<Option<Value>>>| {
            list.as_ref()
                .is_some_and(|list| list.iter().any(Option::is_none))
        };
        match (now, &self.on) {
            (Some(Now::Exists(exists)), _) => *exists != (!null(&self.on) && null(&self.off)),
            (None, _) => null(&self.on),
            (Some(now), Some(_)) => has(&self.on, now),
            (Some(now), None) => !has(&self.off, now) && !matches!(now, Now::Bit(false)),
        }
    }
}
impl Tweak {
    /// Values with the same name share one reading. The machine keys win.
    fn readings(&self, hive: &Hive) -> HashMap<&str, Option<Now>> {
        let mut found: HashMap<&str, Option<Now>> = HashMap::new();
        for machine in [true, false] {
            let of = |read: &&Read| read.key.starts_with("HKLM") == machine;
            for read in self.reads.iter().filter(of) {
                let slot = found.entry(read.slot()).or_default();
                if slot.is_none() {
                    *slot = read.now(hive);
                }
            }
        }
        found
    }
    fn state_in(&self, hive: &Hive) -> Option<usize> {
        if self.id == TRAY_ICONS {
            return tray_icons(hive);
        }
        if self.id == UPDATES {
            return Some(update_policy(hive));
        }
        if self.toggle && self.reads.iter().any(|read| read.each) {
            let on = |read: &Read| {
                let children = hive.subkeys(&read.key);
                let on = |child: &String| {
                    let name = read.name.as_deref().unwrap_or_default();
                    let now = hive.value(&format!(r"{}\{child}", read.key), name);
                    read.on(now.map(Now::Value).as_ref())
                };
                !children.is_empty() && children.iter().all(on)
            };
            return Some(self.reads.iter().any(on).into());
        }
        let now = self.readings(hive);
        if self.toggle {
            let on = |read: &Read| read.on(now[read.slot()].as_ref());
            return Some(self.reads.iter().any(on).into());
        }
        let fallback = |slot: &str| {
            let mut reads = self.reads.iter().filter(|read| read.slot() == slot);
            reads.next_back().and_then(|read| read.default.as_ref())
        };
        let same = |slot: &str, wanted: &Option<Value>| match (
            now.get(slot).and_then(Option::as_ref),
            wanted,
        ) {
            (Some(now), Some(wanted)) => now.is(wanted),
            (Some(_), None) => false,
            (None, wanted) => match (fallback(slot), wanted) {
                (Some(a), Some(b)) => a.same(b),
                (a, b) => a.is_none() && b.is_none(),
            },
        };
        let fits = |state: &Choice| {
            let wanted = state.wanted.as_ref();
            wanted.is_some_and(|w| !w.is_empty() && w.iter().all(|(slot, v)| same(slot, v)))
        };
        let absent = now
            .iter()
            .all(|(slot, now)| now.is_none() && fallback(slot).is_none());
        let states = self.states.iter().position(fits);
        states.or(self.default.filter(|_| absent || self.loose))
    }
}
impl Read {
    fn slot(&self) -> &str {
        self.name.as_deref().unwrap_or("KeyExists")
    }
}
fn update_policy(hive: &Hive) -> usize {
    let has = |name| hive.value(UPDATE_KEY, name).is_some();
    let paused = [
        "PauseUpdatesStartTime",
        "PauseUpdatesExpiryTime",
        "PausedQualityDate",
        "PausedFeatureDate",
    ];
    if paused.into_iter().any(has) {
        2
    } else {
        let later = hive.value(UPDATE_KEY, "DeferFeatureUpdates");
        usize::from(later == Some(Value::Number(1)))
    }
}
/// An earlier version could set aside two files of Windows Update.
fn update_files_moved() -> bool {
    let folder = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    ["WaaSMedicSvc", "wuaueng"].iter().any(|name| {
        let path = format!(r"{folder}\System32\{name}_BAK.dll");
        std::path::Path::new(&path).exists()
    })
}
fn tray_icons(hive: &Hive) -> Option<usize> {
    let shown: Vec<_> = hive
        .subkeys(TRAY_KEY)
        .iter()
        .filter_map(|child| hive.value(&format!(r"{TRAY_KEY}\{child}"), "IsPromoted"))
        .map(|value| value == Value::Number(1))
        .collect();
    match shown.iter().filter(|on| **on).count() {
        _ if shown.is_empty() => None,
        0 => Some(1),
        n if n == shown.len() => Some(0),
        _ => None,
    }
}

/// Changes that the administrator side made and checked, where this side cannot look.
static CONFIRMED: Mutex<BTreeMap<&'static str, usize>> = Mutex::new(BTreeMap::new());

/// The state of every option that exists here.
#[derive(Clone, Default)]
pub struct States(HashMap<&'static str, Option<usize>>);
impl States {
    fn read_in(hive: &Hive) -> Self {
        let mut now = Self(HashMap::new());
        let real = matches!(hive, Hive::User);
        let paths = all().iter().flat_map(|t| &t.reads).map(|read| &*read.task);
        let paths: Vec<_> = paths.filter(|path| real && !path.is_empty()).collect();
        let running = std::thread::spawn(move || crate::tasks::states(&paths));
        for tweak in all().iter().filter(|tweak| !tweak.tasks()) {
            now.0.insert(&tweak.id, tweak.state_in(hive));
        }
        let running = running.join().unwrap_or_default();
        let known = CONFIRMED.lock().map(|known| known.clone());
        let known = known.unwrap_or_default();
        for tweak in all().iter().filter(|tweak| tweak.tasks()) {
            // Windows hides some tasks from people without administrator rights.
            let paths = tweak.reads.iter().map(|read| &*read.task);
            let parts = paths.filter(|path| crate::tasks::exists(path));
            let parts: Option<Vec<bool>> = parts.map(|path| running.get(path).copied()).collect();
            let state = parts.map(|parts| usize::from(parts.contains(&true)));
            let state = state.or_else(|| known.get(&*tweak.id).copied());
            now.0.insert(&tweak.id, state);
        }
        // The stored choice says nothing about later changes, so look at the parts.
        if let Some(master) = find(MASTER) {
            let whole = |preset: &Vec<(String, usize)>| {
                let known = |(id, _): &&(String, usize)| now.0.contains_key(&**id);
                let mut parts = preset.iter().filter(known);
                parts.all(|(id, state)| now.get(id) == Some(*state))
            };
            let state = master.presets.iter().position(whole);
            now.0.insert(&master.id, state);
        }
        now
    }
    pub fn read() -> Self {
        Self::read_in(&Hive::User)
    }
    pub fn get(&self, id: &str) -> Option<usize> {
        self.0.get(id).copied().flatten()
    }
    /// Only for off-screen checks. Nothing is written.
    pub fn pretend(&mut self, id: &'static str, state: usize) {
        self.0.insert(id, Some(state));
    }
    /// Why an option cannot be turned on now.
    pub fn blocked(&self, tweak: &Tweak) -> Option<String> {
        if tweak.id == UPDATES && update_files_moved() {
            let text =
                "Uma versão antiga mudou ficheiros do Windows Update. Repare o Windows primeiro";
            return Some(text.into());
        }
        if self.get(&tweak.id).is_some_and(|state| state > 0) {
            return None;
        }
        let unmet = |(id, state): &&(String, usize)| {
            find(id).is_some_and(|other| match self.get(id) {
                // A list only has to be something other than its first entry, turned off.
                Some(now) if !other.toggle && *state == 1 && other.service() => now == 0,
                now => now != Some(*state),
            })
        };
        let (id, state) = tweak.needs.iter().find(unmet)?;
        let other = find(id)?;
        let state = other.state_name(Some(*state)).to_lowercase();
        Some(format!("Precisa de “{}” em “{state}”", other.title))
    }
    /// The option and the others that the original changes with it.
    pub fn plan(&self, id: &'static str, state: usize) -> Vec<(&'static Tweak, usize)> {
        let mut plan: Vec<(&'static Tweak, usize)> = Vec::new();
        let mut queue = VecDeque::from([(id, state)]);
        while let Some((id, state)) = queue.pop_front() {
            let Some(tweak) = find(id).filter(|t| plan.iter().all(|(known, _)| known.id != t.id))
            else {
                continue;
            };
            plan.push((tweak, state));
            queue.extend(tweak.before.iter().map(|(id, state)| (&**id, *state)));
            if let Some(parts) = tweak.presets.get(state) {
                queue.extend(parts.iter().map(|(id, state)| (&**id, *state)));
            }
            if tweak.toggle && state == 1 {
                queue.extend(tweak.also.iter().map(|(id, state)| (&**id, *state)));
            }
            if (tweak.toggle || tweak.service()) && state == 0 {
                for other in all() {
                    let needs = other.needs.iter().any(|need| *need == (id.to_owned(), 1));
                    if needs && other.toggle && self.get(&other.id) == Some(1) {
                        queue.push_back((&other.id, 0));
                    }
                }
            }
        }
        plan
    }
}

/// Subkeys and values of the keys of this process, for the app list.
pub fn subkeys(key: &str) -> Vec<String> {
    Hive::User.subkeys(key)
}
/// Also true for a key that is there but closed to this person.
pub fn key_exists(key: &str) -> bool {
    matches!(
        Hive::User.open(key, KEY_READ),
        Ok(_) | Err(ERROR_ACCESS_DENIED)
    )
}
pub fn value(key: &str, name: &str) -> Option<Value> {
    Hive::User.value(key, name)
}
/// Without this, games keep asking for the Game Bar after its removal.
pub fn quiet_game_bar(sid: &str) -> Result<(), u32> {
    if !valid_sid(sid) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    write_game_bar(&Hive::Other(sid.into()))
}
fn write_game_bar(hive: &Hive) -> Result<(), u32> {
    let text = |key: &str, name: &str, value: &str| {
        let bytes: Vec<u8> = wide(value).iter().flat_map(|c| c.to_le_bytes()).collect();
        hive.write(key, name, REG_SZ, &bytes)
    };
    for link in ["ms-gamebar", "ms-gamebarservices"] {
        let key = format!(r"HKCR\{link}");
        text(&key, "", &format!("URL:{link}"))?;
        text(&key, "URL Protocol", "")?;
        text(&key, "NoOpenWith", "")?;
        let folder = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        let command = format!(r#""{folder}\System32\systray.exe""#);
        text(&format!(r"{key}\shell\open\command"), "", &command)?;
    }
    for (key, name) in [
        (
            r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR",
            "AppCaptureEnabled",
        ),
        (r"HKCU\System\GameConfigStore", "GameDVR_Enabled"),
        (
            r"HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR",
            "AllowGameDVR",
        ),
    ] {
        hive.write(key, name, REG_DWORD, &0u32.to_le_bytes())?;
    }
    Ok(())
}

// The two lock-screen tips flags belong together. Keep the original registry
// types as well as the bytes. A read error must never mean "value absent".
type RegistryValue = (u32, Vec<u8>);

fn overlay_value(hive: &Hive, step: &Step) -> Result<Option<RegistryValue>, u32> {
    match hive
        .open(&step.key, KEY_READ)
        .and_then(|key| key.try_raw(&step.name))
    {
        Ok(value) => Ok(Some(value)),
        Err(code) if missing(code) => Ok(None),
        Err(code) => Err(code),
    }
}

fn restore_overlay(hive: &Hive, step: &Step, old: &Option<RegistryValue>) -> Result<(), u32> {
    let now = overlay_value(hive, step)?;
    if &now == old {
        return Ok(());
    }
    // Preserve a concurrent edit that does not match our attempted write.
    let Some(Value::Number(target)) = step.value else {
        return Err(ERROR_INVALID_DATA);
    };
    if now != Some((REG_DWORD, target.to_le_bytes().to_vec())) {
        return Err(ERROR_INVALID_DATA);
    }
    match old {
        Some((kind, bytes)) => hive.write(&step.key, &step.name, *kind, bytes)?,
        None => hive.delete(&step.key, &step.name)?,
    }
    if &overlay_value(hive, step)? == old {
        Ok(())
    } else {
        Err(ERROR_INVALID_DATA)
    }
}

fn run_overlay(
    hive: &Hive,
    steps: &[Step],
    mut run: impl FnMut(&Step) -> Result<(), u32>,
) -> Result<(), u32> {
    let originals = steps
        .iter()
        .map(|step| {
            if step.action != Do::Set || step.kind.unwrap_or(REG_DWORD) != REG_DWORD {
                return Err(ERROR_INVALID_PARAMETER);
            }
            Ok((step, overlay_value(hive, step)?))
        })
        .collect::<Result<Vec<_>, u32>>()?;
    for (index, (step, _)) in originals.iter().enumerate() {
        if let Err(code) = run(step) {
            // Even the failing operation can have written before its read-back failed.
            let mut restored = true;
            for (attempted, old) in originals[..=index].iter().rev() {
                restored &= restore_overlay(hive, attempted, old).is_ok();
            }
            return Err(if restored {
                code
            } else {
                ERROR_CAN_NOT_COMPLETE
            });
        }
    }
    Ok(())
}

fn run_all(hive: &Hive, plan: &[(&Tweak, usize)]) -> Result<(), u32> {
    for (tweak, state) in plan {
        let state = tweak.states.get(*state).ok_or(ERROR_INVALID_PARAMETER)?;
        if tweak.id == "privacy-lock-screen-overlay" {
            run_overlay(hive, &state.steps, |step| hive.run(step))?;
            continue;
        }
        for step in &state.steps {
            hive.run(step)?;
        }
    }
    Ok(())
}

pub fn user_sid() -> Option<String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut data = [0u64; 32];
        let mut size = 0;
        let read = GetTokenInformation(token, TokenUser, data.as_mut_ptr().cast(), 256, &mut size);
        CloseHandle(token);
        let mut text = null_mut();
        let user = data.as_ptr().cast::<TOKEN_USER>();
        if read == 0 || ConvertSidToStringSidW((*user).User.Sid, &mut text) == 0 {
            return None;
        }
        let length = (0..).take_while(|i| *text.add(*i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Some(sid)
    }
}
fn valid_sid(sid: &str) -> bool {
    let person = sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-");
    person && sid.len() < 90 && sid[2..].chars().all(|c| c.is_ascii_digit() || c == '-')
}
/// The administrator side: the person, then option=state pairs from the list above.
pub fn elevated(args: &[String]) -> i32 {
    let run = || {
        let (sid, pairs) = args.split_first().ok_or(ERROR_INVALID_PARAMETER)?;
        if !valid_sid(sid) || pairs.is_empty() {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let read = |pair: &String| {
            let (id, state) = pair.split_once('=')?;
            let tweak = find(id)?;
            let state = state.parse().ok()?;
            (state < tweak.states.len()).then_some((tweak, state))
        };
        let plan: Option<Vec<_>> = pairs.iter().map(read).collect();
        let hive = Hive::Other(sid.clone());
        if !hive.exists("HKCU\\Software") {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        run_all(&hive, &plan.ok_or(ERROR_INVALID_PARAMETER)?)
    };
    run().map_or_else(|error: u32| error.max(1) as i32, |()| 0)
}

pub struct Done {
    pub text: String,
    /// Folder windows and the taskbar show the change only after a restart.
    pub explorer: bool,
    /// Every state after the change, as Windows has it.
    pub now: States,
    /// What the person still has to do to see the change.
    pub wait: &'static str,
    /// The states before, for a way back. Empty when one of them is not known.
    pub undo: Vec<(&'static str, usize)>,
}
/// What puts everything back that a change is about to change.
pub fn way_back(before: &States, plan: &[(&'static Tweak, usize)]) -> Vec<(&'static str, usize)> {
    let changed = plan
        .iter()
        // Without a state of its own this one follows from its parts, which come after it.
        .filter(|(tweak, _)| tweak.id != MASTER || before.get(MASTER).is_some())
        .filter(|(tweak, state)| before.get(&tweak.id) != Some(*state));
    let back: Option<Vec<_>> = changed
        .map(|(tweak, _)| Some((&*tweak.id, before.get(&tweak.id)?)))
        .collect();
    back.unwrap_or_default()
}
pub fn change(window: HWND, id: &str, state: usize) -> Result<Done, String> {
    let tweak = find(id).ok_or("Opção desconhecida")?;
    let before = States::read();
    if tweak.toggle
        && state == 1
        && let Some(reason) = before.blocked(tweak)
    {
        return Err(format!("{reason}."));
    }
    let plan = before.plan(&tweak.id, state);
    carry_out(window, &before, plan, "")
}
/// Returns to the states of `Done::undo`, exactly those and no linked ones.
pub fn undo(window: HWND, back: &[(&'static str, usize)]) -> Result<Done, String> {
    let plan: Option<Vec<_>> = back.iter().map(|(id, s)| Some((find(id)?, *s))).collect();
    let plan = plan
        .filter(|plan| !plan.is_empty())
        .ok_or("Não há nada para anular")?;
    let (first, state) = plan[0];
    let what = match plan.len() {
        1 => format!(
            "{}: {}",
            first.title,
            first.state_name(Some(state)).to_lowercase()
        ),
        n => format!("{n} opções voltaram ao que eram"),
    };
    let remark = match plan.len() {
        1 => " (anulado)".into(),
        n => format!(" (anulado, com mais {})", n - 1),
    };
    let done = carry_out(window, &States::read(), plan, &remark)?;
    Ok(Done {
        text: format!("Anulado. {what}.{}", done.wait),
        undo: Vec::new(),
        ..done
    })
}
/// Writes the states, the first one being the choice of the person, and checks all.
fn carry_out(
    window: HWND,
    before: &States,
    plan: Vec<(&'static Tweak, usize)>,
    remark: &str,
) -> Result<Done, String> {
    let (tweak, state) = plan[0];
    let id = &*tweak.id;
    let admin = plan
        .iter()
        .flat_map(|(tweak, state)| &tweak.states[*state].steps)
        .any(Step::admin);
    let mut result = if admin {
        Err(ERROR_ACCESS_DENIED)
    } else {
        run_all(&Hive::User, &plan)
    };
    if result == Err(ERROR_ACCESS_DENIED) {
        let sid = user_sid().ok_or("Não foi possível identificar o utilizador")?;
        let pairs: Vec<_> = plan.iter().map(|(t, s)| format!("{}={s}", t.id)).collect();
        let args = format!("{ARGUMENT} {sid} {}", pairs.join(" "));
        result = check(crate::system::run_elevated(window, &args)?);
        if result.is_ok()
            && let Ok(mut known) = CONFIRMED.lock()
        {
            known.extend(
                plan.iter()
                    .filter(|(t, _)| t.tasks())
                    .map(|(t, s)| (&*t.id, *s)),
            );
        }
    }
    let after = States::read();
    let wrong: Vec<_> = plan
        .iter()
        .filter(|(t, s)| after.get(&t.id) != Some(*s))
        .map(|(t, _)| &*t.title)
        .collect();
    let log = |note: &str| {
        crate::history::option(&format!(
            "{}: {} → {}{remark}{note}",
            tweak.title,
            tweak.state_name(before.get(id)),
            tweak.state_name(Some(state)),
        ));
    };
    match result {
        Err(ERROR_ACCESS_DENIED) => {
            log(" (recusado pelo Windows)");
            return Err("O Windows não permite que outro programa altere esta opção.".into());
        }
        Err(ERROR_CAN_NOT_COMPLETE)
            if plan
                .iter()
                .any(|(t, _)| t.id == "privacy-lock-screen-overlay") =>
        {
            log(" (reposição não confirmada)");
            return Err(
                "Não foi possível confirmar a reposição das opções de dicas do ecrã de bloqueio."
                    .into(),
            );
        }
        Err(error) => {
            log(" (falhou)");
            return Err(format!("A alteração não ficou completa · Windows {error}"));
        }
        Ok(()) if !wrong.is_empty() => {
            log(" (não confirmado)");
            return Err(format!("O Windows não manteve: {}.", wrong.join(", ")));
        }
        Ok(()) => log(""),
    }
    // Slow programs take their time to answer, so the window does not wait.
    let told = plan.clone();
    std::thread::spawn(move || refresh(&told));
    let others = match plan.len() - 1 {
        0 => String::new(),
        1 => format!(" Também mudou “{}”.", plan[1].0.title),
        n => format!(" Também mudaram {n} opções ligadas a esta."),
    };
    let explorer = plan.iter().any(|(tweak, _)| tweak.restart == "explorer");
    let wait = if plan.iter().any(|(tweak, _)| tweak.reboot) {
        " Reinicie o PC para ver a mudança."
    } else if explorer {
        " Reinicie o Explorador para ver a mudança."
    } else {
        ""
    };
    Ok(Done {
        text: format!(
            "{}: {} e confirmado.{others}{wait}",
            tweak.title,
            tweak.state_name(Some(state)).to_lowercase()
        ),
        explorer,
        wait,
        undo: way_back(before, &plan),
        now: after,
    })
}

fn announce(area: Option<&str>) {
    let text = area.map(wide);
    let text = text.as_ref().map_or(0, |text| text.as_ptr() as isize);
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            text,
            SMTO_ABORTIFHUNG,
            200,
            null_mut(),
        );
    }
}
/// Tells open programs about the change, without closing any window.
fn refresh(plan: &[(&Tweak, usize)]) {
    let restarts = |name| plan.iter().any(|(tweak, _)| tweak.restart == name);
    if restarts("intl") {
        announce(Some("intl"));
    } else {
        announce(Some("ImmersiveColorSet"));
        announce(None);
    }
    if restarts("startmenuexperiencehost") {
        // Windows opens it again with the next use of the Start menu.
        end_process("StartMenuExperienceHost.exe");
    }
}
fn end_process(name: &str) {
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return;
        }
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list, &mut row);
        while more != 0 {
            let length = row.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let found = String::from_utf16_lossy(&row.szExeFile[..length]);
            if found.eq_ignore_ascii_case(name) {
                // Other people's copies refuse this without administrator rights.
                let handle = OpenProcess(PROCESS_TERMINATE, 0, row.th32ProcessID);
                if !handle.is_null() {
                    TerminateProcess(handle, 0);
                    CloseHandle(handle);
                }
            }
            more = Process32NextW(list, &mut row);
        }
        CloseHandle(list);
    }
}
/// Closes the desktop shell. Windows starts it again by itself.
pub fn restart_explorer() -> Result<(), String> {
    let shell = || unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut process);
        process
    };
    let old = shell();
    if old != 0 {
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, old);
            if handle.is_null() {
                return Err("Não foi possível reiniciar o Explorador.".into());
            }
            // A result other than zero asks Windows for a new one.
            let ended = TerminateProcess(handle, 1);
            CloseHandle(handle);
            if ended == 0 {
                return Err("Não foi possível reiniciar o Explorador.".into());
            }
        }
    }
    let wait = |limit: u64| {
        let start = std::time::Instant::now();
        while start.elapsed().as_secs() < limit {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if shell() != 0 && shell() != old {
                return true;
            }
        }
        false
    };
    if wait(5) {
        return Ok(());
    }
    let folder = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let started = std::process::Command::new(format!(r"{folder}\explorer.exe")).spawn();
    if started.is_ok() && wait(8) {
        Ok(())
    } else {
        Err("O Explorador não voltou a abrir. Prima Ctrl+Shift+Esc e execute explorer.exe.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Area(Hive);
    impl Area {
        fn new(name: &str) -> Self {
            let root = format!(r"Software\WinhanceTest-{}-{name}", std::process::id());
            Self(Hive::Sandbox(root))
        }
    }
    impl Drop for Area {
        fn drop(&mut self) {
            if let Hive::Sandbox(root) = &self.0 {
                unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(root).as_ptr()) };
            }
        }
    }

    #[test]
    fn lock_screen_overlay_does_not_leave_the_first_value_on_second_step_failure() {
        let area = Area::new("overlay");
        let hive = &area.0;
        let list: Vec<Tweak> = serde_json::from_str(include_str!("tweaks.json")).unwrap();
        let mut option = list
            .into_iter()
            .find(|t| t.id == "privacy-lock-screen-overlay")
            .unwrap();
        let steps = &mut option.states[1].steps;
        assert_eq!(steps.len(), 2);
        // Force Hive::set to reject only the second operation.
        steps[1].value = None;
        let first = &steps[0];
        let key = first.key.clone();
        let name = first.name.clone();
        for previous in [None, Some((REG_BINARY, vec![1, 0, 7]))] {
            if let Some((kind, ref bytes)) = previous {
                hive.write(&key, &name, kind, bytes).unwrap();
            }
            assert_eq!(run_all(hive, &[(&option, 1)]), Err(ERROR_INVALID_PARAMETER));
            assert_eq!(
                hive.open(&key, KEY_READ).ok().and_then(|k| k.raw(&name)),
                previous
            );
        }
    }

    #[test]
    fn lock_screen_overlay_recovers_before_or_after_second_write_and_respects_later_edits() {
        let area = Area::new("overlay-failures");
        let hive = &area.0;
        let option = everything()
            .iter()
            .find(|t| t.id == "privacy-lock-screen-overlay")
            .unwrap();
        for state in [0, 1] {
            let steps = &option.states[state].steps;
            let (first, second) = (&steps[0], &steps[1]);
            for mode in 0..3 {
                hive.write(&first.key, &first.name, REG_BINARY, &[11, 22])
                    .unwrap();
                hive.delete(&second.key, &second.name).unwrap();
                let result = run_overlay(hive, steps, |step| {
                    if step.name == first.name {
                        return hive.run(step);
                    }
                    if mode != 0 {
                        hive.run(step)?;
                    }
                    if mode == 2 {
                        hive.write(&first.key, &first.name, REG_DWORD, &42u32.to_le_bytes())?;
                    }
                    Err(ERROR_ACCESS_DENIED)
                });
                assert_eq!(overlay_value(hive, second), Ok(None));
                if mode == 2 {
                    assert_eq!(result, Err(ERROR_CAN_NOT_COMPLETE));
                    assert_eq!(hive.value(&first.key, &first.name), Some(Value::Number(42)));
                } else {
                    assert_eq!(result, Err(ERROR_ACCESS_DENIED));
                    assert_eq!(
                        overlay_value(hive, first),
                        Ok(Some((REG_BINARY, vec![11, 22])))
                    );
                }
            }
            run_all(hive, &[(option, state)]).unwrap();
            for step in steps {
                assert_eq!(hive.value(&step.key, &step.name), step.value);
            }
        }
    }

    #[test]
    fn the_list_is_consistent() {
        let mut ids = std::collections::HashSet::new();
        for tweak in everything() {
            assert!(ids.insert(&tweak.id), "{}", tweak.id);
            assert!(!tweak.title.is_empty() && !tweak.detail.is_empty());
            assert!(tweak.states.len() >= 2, "{}", tweak.id);
            assert_eq!(tweak.toggle, tweak.states[0].name.is_empty());
            for state in [tweak.recommended, tweak.default].into_iter().flatten() {
                assert!(state < tweak.states.len());
            }
            for step in tweak.states.iter().flat_map(|state| &state.steps) {
                let hive = step.key.split('\\').next().unwrap();
                let known = ["HKCU", "HKLM", "HKCR"].contains(&hive);
                let plain = matches!(step.action, Do::Icon | Do::Task | Do::Wake);
                assert!(known != plain, "{}", tweak.id);
                if step.action == Do::Remove {
                    assert!(step.key.split('\\').count() >= 4, "{}", step.key);
                }
            }
        }
        for tweak in everything() {
            let presets = tweak.presets.iter().flatten();
            for (id, state) in tweak
                .needs
                .iter()
                .chain(&tweak.also)
                .chain(&tweak.before)
                .chain(presets)
            {
                let other = everything().iter().find(|t| t.id == *id).expect(id);
                assert!(*state < other.states.len());
            }
        }
        assert_eq!(ids.len(), 363);
    }

    /// Runs the real registry code for every option and state below a test key.
    #[test]
    fn every_state_is_written_and_recognised() {
        std::thread::scope(|scope| {
            for part in 0..4 {
                scope.spawn(move || {
                    let written = |tweak: &&Tweak| !tweak.tasks();
                    let all = everything().iter().filter(written);
                    for tweak in all.skip(part).step_by(4) {
                        let area = Area::new(&tweak.id);
                        let hive = &area.0;
                        if tweak.id == TRAY_ICONS {
                            for child in ["1", "2"] {
                                hive.make(&format!(r"{TRAY_KEY}\{child}")).unwrap();
                            }
                        }
                        for read in &tweak.reads {
                            if service(&read.key).is_some() {
                                hive.make(&read.key).unwrap();
                            }
                            for child in ["{A}", "{B}"].iter().filter(|_| read.each) {
                                hive.make(&format!(r"{}\{child}", read.key)).unwrap();
                            }
                        }
                        let order = (0..tweak.states.len()).chain((0..tweak.states.len()).rev());
                        for state in order.filter(|s| !tweak.states[*s].steps.is_empty()) {
                            run_all(hive, &[(tweak, state)]).unwrap();
                            assert_eq!(tweak.state_in(hive), Some(state), "{}", tweak.id);
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn game_bar_links_are_replaced() {
        let area = Area::new("game");
        write_game_bar(&area.0).unwrap();
        let command = area.0.value(r"HKCR\ms-gamebar\shell\open\command", "");
        assert!(matches!(command, Some(Value::Text(text)) if text.ends_with("systray.exe\"")));
        assert_eq!(quiet_game_bar("S-1-5-18"), Err(ERROR_INVALID_PARAMETER));
    }

    #[test]
    fn neighbouring_bits_and_bytes_are_kept() {
        let area = Area::new("bits");
        let hive = &area.0;
        let tweak = |id| everything().iter().find(|t| t.id == id).unwrap();
        let clicks = tweak("explorer-customization-click-items");
        let read = &clicks.reads[0];
        let (key, name) = (&*read.key, read.name.as_deref().unwrap());
        let old = [0x24, 0, 0, 0, 0x1F, 0x28, 0, 0, 7, 9];
        hive.write(key, name, REG_BINARY, &old).unwrap();
        for state in [0, 1, 0] {
            run_all(hive, &[(clicks, state)]).unwrap();
            let mut now = hive.bytes(key, name).unwrap();
            assert_eq!(now[4] & !0x20, old[4]);
            now[4] = old[4];
            assert_eq!(now, old);
        }
    }

    #[test]
    fn parts_of_a_text_and_other_services_are_kept() {
        assert_eq!(with_part("", "A", "1"), "A=1;");
        assert_eq!(with_part("VRR=0;a=1;X=y=z;", "A", "0"), "VRR=0;a=0;X=y=z;");
        let area = Area::new("parts");
        let hive = &area.0;
        let tweak = |id| everything().iter().find(|t| t.id == id).unwrap();
        let (hdr, flip) = (
            tweak("gaming-directx-auto-hdr"),
            tweak("gaming-directx-flip-model"),
        );
        run_all(hive, &[(hdr, 1), (flip, 0)]).unwrap();
        assert_eq!(
            (hdr.state_in(hive), flip.state_in(hive)),
            (Some(1), Some(0))
        );
        // A service that is not installed is never created.
        let fax = tweak("gaming-fax-service");
        run_all(hive, &[(fax, 0)]).unwrap();
        assert!(!hive.exists(&fax.reads[0].key));
        assert_eq!(
            service(r"HKLM\SYSTEM\CurrentControlSet\Services\Fax"),
            Some("Fax")
        );
        assert_eq!(
            service(r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters"),
            None
        );
        // One network adapter that differs turns the whole option off.
        let nagle = tweak("gaming-nagle-algorithm");
        let key = &nagle.reads[0].key;
        for child in ["a", "b"] {
            hive.make(&format!(r"{key}\{child}")).unwrap();
        }
        assert_eq!(nagle.state_in(hive), Some(1));
        run_all(hive, &[(nagle, 0)]).unwrap();
        assert_eq!(nagle.state_in(hive), Some(0));
    }

    #[test]
    fn visual_effects_follow_their_preset_until_one_changes() {
        let mut now = States::default();
        for tweak in all() {
            now.0.insert(&tweak.id, Some(1));
        }
        let plan = now.plan("window-animation", 0);
        assert_eq!(plan.len(), 2);
        assert_eq!((&*plan[1].0.id, plan[1].1), ("visual-effects-mode", 3));
        let fast = now.plan("visual-effects-mode", 2);
        assert_eq!((fast.len(), fast[0].1), (18, 2));
        assert!(fast[1..].iter().all(|(_, state)| *state == 0));
    }

    #[test]
    fn a_service_that_is_off_blocks_what_depends_on_it() {
        let Some(fetch) = find("gaming-performance-prefetch") else {
            return;
        };
        let mut now = States::default();
        now.0.insert("gaming-performance-prefetch", Some(0));
        for (state, blocked) in [(0, true), (1, false), (2, false)] {
            now.0.insert("gaming-sysmain-service", Some(state));
            assert_eq!(now.blocked(fetch).is_some(), blocked, "{state}");
        }
        now.0.insert("gaming-performance-prefetch", Some(1));
        assert_eq!(now.plan("gaming-sysmain-service", 0).len(), 2);
        assert_eq!(now.plan("gaming-sysmain-service", 1).len(), 1);
    }

    /// Switching something on never sounds like switching it off.
    #[test]
    fn a_switch_says_what_it_does_when_it_is_on() {
        for tweak in everything().iter().filter(|tweak| tweak.toggle) {
            let first = tweak.detail.split(' ').next().unwrap_or_default();
            let against = first == "Nega";
            assert!(
                !against && !tweak.detail.contains("indisponível no Windows"),
                "{}",
                tweak.id
            );
        }
    }

    #[test]
    fn risky_choices_have_a_warning() {
        let tweak = |id| everything().iter().find(|t| t.id == id).unwrap();
        for id in [
            "gaming-memory-integrity",
            "gaming-virtualization-based-security",
        ] {
            assert!(tweak(id).warning(0).is_some() && tweak(id).warning(1).is_none());
        }
        // The original recommends less protection here. This program does not.
        for (id, risky) in [
            ("security-uac-level", 4),
            ("security-smart-app-control", 0),
            ("privacy-lock-screen", 0),
        ] {
            assert!(tweak(id).warning(risky).is_some() && tweak(id).recommended.is_none());
        }
        let updates = tweak(UPDATES);
        assert!(updates.warning(2).is_some() && updates.warning(0).is_none());
        assert_eq!(
            updates.names().count(),
            3,
            "the original refuses the last one"
        );
    }

    #[test]
    fn linked_options_change_together() {
        let mut now = States::default();
        for tweak in all() {
            now.0.insert(&tweak.id, Some(1));
        }
        let ids = |plan: Vec<(&Tweak, usize)>| -> Vec<(String, usize)> {
            plan.iter().map(|(t, s)| (t.id.clone(), *s)).collect()
        };
        let typing = ("privacy-improve-inking-typing".to_owned(), 0);
        assert!(ids(now.plan("privacy-diagnostics", 0)).contains(&typing));
        assert_eq!(ids(now.plan("privacy-diagnostics", 1)).len(), 1);
        let deny = now.plan(MASTER, 1);
        assert!(deny.len() > 10 && deny[1..].iter().all(|(_, state)| *state == 0));
        now.0.insert("privacy-diagnostics", Some(0));
        now.0.insert("privacy-improve-inking-typing", Some(0));
        let inking = find("privacy-improve-inking-typing").unwrap();
        assert!(now.blocked(inking).is_some());
        now.0.insert("privacy-improve-inking-typing", Some(1));
        assert!(now.blocked(inking).is_none(), "it can always be turned off");
    }

    /// With real writes, in a part of the registry made for this test.
    #[test]
    fn undo_puts_back_every_option_that_one_click_changed() {
        for (master, states) in [(MASTER, 0..2), ("visual-effects-mode", 0..3)] {
            for state in states {
                for turn in 0..2 {
                    let area = Area::new(&format!("undo-{master}-{state}-{turn}"));
                    let hive = &area.0;
                    let parts: Vec<_> = States::read_in(hive).plan(master, state);
                    assert!(parts.len() > 10, "{master} {state}");
                    // The person had a mixture of their own.
                    let own: Vec<_> = parts[1..]
                        .iter()
                        .enumerate()
                        .map(|(n, (tweak, _))| (*tweak, (n + turn) % 2))
                        .collect();
                    run_all(hive, &own).unwrap();
                    let parent = find(master).unwrap();
                    let custom = parent.states.len() - 1;
                    run_all(hive, &[(parent, custom)]).unwrap();
                    let before = States::read_in(hive);
                    let plan = before.plan(master, state);
                    let back = way_back(&before, &plan);
                    assert!(!back.is_empty(), "{master} {state}: nothing to undo");
                    run_all(hive, &plan).unwrap();
                    let changed = States::read_in(hive);
                    assert_eq!(changed.get(master), Some(state));
                    assert!(back.iter().all(|(id, old)| changed.get(id) != Some(*old)));
                    let pairs: Vec<_> =
                        back.iter().map(|(id, s)| (find(id).unwrap(), *s)).collect();
                    run_all(hive, &pairs).unwrap();
                    let after = States::read_in(hive);
                    for (tweak, _) in &plan {
                        assert_eq!(after.get(&tweak.id), before.get(&tweak.id), "{}", tweak.id);
                    }
                }
            }
        }
    }
    #[test]
    fn there_is_no_way_back_to_a_state_that_is_not_known() {
        let mut before = States::default();
        let plan = [("security-uac-level", 1), ("privacy-lock-screen", 1)]
            .map(|(id, state)| (find(id).unwrap(), state));
        before.pretend("security-uac-level", 4);
        assert!(way_back(&before, &plan).is_empty());
        before.pretend("privacy-lock-screen", 1);
        // What did not change is left alone.
        assert_eq!(way_back(&before, &plan), [("security-uac-level", 4)]);
        assert!(undo(std::ptr::null_mut(), &[]).is_err());
    }

    #[test]
    fn the_administrator_side_refuses_anything_unknown() {
        let sid = user_sid().unwrap();
        assert!(valid_sid(&sid), "{sid}");
        let run = |args: &[&str]| elevated(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        for args in [
            &[][..],
            &[&*sid],
            &[&*sid, "other=1"],
            &[&*sid, "privacy-lock-screen=9"],
            &[&*sid, "privacy-lock-screen"],
            &["S-1-5-18", "privacy-lock-screen=1"],
            &[r"S-1-5-21-1\..\x", "privacy-lock-screen=1"],
        ] {
            assert_eq!(run(args), ERROR_INVALID_PARAMETER as i32, "{args:?}");
        }
    }
    /// Prints what this version reads, to compare with the original.
    #[test]
    #[ignore = "only for a comparison by hand"]
    fn print_states() {
        let now = States::read();
        for tweak in all() {
            println!(
                "STATE {} {}",
                tweak.id,
                now.get(&tweak.id).map_or(-1, |s| s as i32)
            );
        }
    }
    #[test]
    fn rules_are_the_ones_that_windows_reads() {
        let tweak = |id: &str| everything().iter().find(|t| t.id == id).unwrap();
        let paint: Vec<_> = everything().iter().filter(|t| t.app == "paint").collect();
        assert_eq!(paint.len(), 5);
        for step in paint.iter().flat_map(|t| &t.states).flat_map(|s| &s.steps) {
            let key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint";
            assert_eq!(step.key, key);
        }
        // Without the level, Windows goes on with its usual notices.
        let notices = tweak("updates-notification-level");
        let area = Area::new("notices");
        let hive = &area.0;
        let key = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";
        assert_eq!(notices.state_in(hive), Some(1));
        run_all(hive, &[(notices, 0)]).unwrap();
        for name in ["SetUpdateNotificationLevel", "UpdateNotificationLevel"] {
            assert_eq!(hive.value(key, name), Some(Value::Number(1)));
        }
        assert_eq!(notices.state_in(hive), Some(0));
        run_all(hive, &[(notices, 1)]).unwrap();
        assert_eq!(hive.value(key, "UpdateNotificationLevel"), None);
    }

    #[test]
    fn options_need_a_rule_and_a_program_that_exist() {
        let mut ruled = everything().iter().filter(|t| !t.rule.is_empty());
        assert!(ruled.all(|t| t.ruled() || find(&t.id).is_none()));
        let shown = |t: &Tweak| all().iter().any(|other| other.id == t.id);
        for tweak in everything().iter().filter(|t| !t.app.is_empty()) {
            assert!(PROGRAMS.contains(&&*tweak.app), "{}", tweak.id);
            let here = find(&tweak.id).is_some();
            assert_eq!(shown(tweak), here && installed(&tweak.app), "{}", tweak.id);
        }
        assert!(installed("") && known().len() >= all().len());
    }

    #[test]
    fn this_windows_can_be_read() {
        let now = States::read();
        assert!(all().len() > 150, "{}", all().len());
        assert_eq!(now.0.len(), all().len());
        assert!(
            all()
                .iter()
                .filter(|t| t.toggle && !t.tasks())
                .all(|t| now.get(&t.id).is_some())
        );
    }
}
