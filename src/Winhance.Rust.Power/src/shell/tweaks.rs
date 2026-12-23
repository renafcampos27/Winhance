//! Privacy and Customize options taken from the original Winhance.
//! Regenerate tweaks.json with extras/export_rust_options.py.
//! Each state is a list of registry steps. Steps outside the user's own keys run
//! in a second copy of this program that has administrator rights.
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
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
}
#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    name: String,
    steps: Vec<Step>,
    #[serde(rename = "match")]
    wanted: Option<HashMap<String, Option<Value>>>,
}
#[derive(Deserialize)]
struct Read {
    #[serde(rename = "k")]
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
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Privacy,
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
}

fn everything() -> &'static [Tweak] {
    static ALL: OnceLock<Vec<Tweak>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("tweaks.json")).expect("embedded option list")
    })
}
/// Only the options that exist in this version of Windows.
pub fn all() -> &'static [&'static Tweak] {
    static HERE: OnceLock<Vec<&'static Tweak>> = OnceLock::new();
    HERE.get_or_init(|| {
        let (build, revision) = version();
        let fits = |t: &&Tweak| t.fits(build, revision);
        everything().iter().filter(fits).collect()
    })
}
pub fn find(id: &str) -> Option<&'static Tweak> {
    all().iter().find(|tweak| tweak.id == id).copied()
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
    /// Names of the states of a list option. An empty state cannot be chosen.
    pub fn names(&self) -> impl Iterator<Item = (usize, &str)> {
        let real = |(_, state): &(usize, &Choice)| !state.steps.is_empty();
        let states = self.states.iter().enumerate();
        states.filter(real).map(|(i, state)| (i, &*state.name))
    }
    pub fn state_name(&self, state: Option<usize>) -> &str {
        match state {
            Some(0) if self.toggle => "Desligado",
            Some(1) if self.toggle => "Ligado",
            Some(state) => &self.states[state].name,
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

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn check(status: u32) -> Result<(), u32> {
    if status == 0 { Ok(()) } else { Err(status) }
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
        let missing = |error| matches!(error, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND);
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
            Do::Delete => {
                let handle = match self.open(key, KEY_READ | KEY_SET_VALUE) {
                    Err(error) if missing(error) => return Ok(()),
                    other => other?,
                };
                match check(unsafe { RegDeleteValueW(handle.0, wide(name).as_ptr()) }) {
                    Err(error) if !missing(error) => Err(error),
                    _ => Ok(()),
                }
            }
            Do::Set => self.set(key, step),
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
        let name = wide(name);
        let (mut kind, mut size) = (0, 0);
        let read = |kind: &mut u32, data: *mut u8, size: &mut u32| unsafe {
            RegQueryValueExW(self.0, name.as_ptr(), null(), kind, data, size)
        };
        if read(&mut kind, null_mut(), &mut size) != 0 {
            return None;
        }
        let mut bytes = vec![0; size as usize];
        if read(&mut kind, bytes.as_mut_ptr(), &mut size) != 0 {
            return None;
        }
        bytes.truncate(size as usize);
        Some((kind, bytes))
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

/// The state of every option that exists here.
#[derive(Clone, Default)]
pub struct States(HashMap<&'static str, Option<usize>>);
impl States {
    fn read_in(hive: &Hive) -> Self {
        let mut now = Self(HashMap::new());
        for tweak in all() {
            now.0.insert(&tweak.id, tweak.state_in(hive));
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
        if self.get(&tweak.id).is_some_and(|state| state > 0) {
            return None;
        }
        let unmet =
            |(id, state): &&(String, usize)| find(id).is_some() && self.get(id) != Some(*state);
        let (id, state) = tweak.needs.iter().find(unmet)?;
        let other = find(id)?;
        let state = other.state_name(Some(*state)).to_lowercase();
        Some(format!("Precisa de “{}” em “{state}”", other.title))
    }
    /// The option and the others that the original changes with it.
    fn plan(&self, id: &'static str, state: usize) -> Vec<(&'static Tweak, usize)> {
        let mut plan: Vec<(&'static Tweak, usize)> = Vec::new();
        let mut queue = VecDeque::from([(id, state)]);
        while let Some((id, state)) = queue.pop_front() {
            let Some(tweak) = find(id).filter(|t| plan.iter().all(|(known, _)| known.id != t.id))
            else {
                continue;
            };
            plan.push((tweak, state));
            if let Some(parts) = tweak.presets.get(state) {
                queue.extend(parts.iter().map(|(id, state)| (&**id, *state)));
            }
            if tweak.toggle && state == 1 {
                queue.extend(tweak.also.iter().map(|(id, state)| (&**id, *state)));
            }
            if tweak.toggle && state == 0 {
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

fn run_all(hive: &Hive, plan: &[(&Tweak, usize)]) -> Result<(), u32> {
    for (tweak, state) in plan {
        let state = tweak.states.get(*state).ok_or(ERROR_INVALID_PARAMETER)?;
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
    }
    let after = States::read();
    let wrong: Vec<_> = plan
        .iter()
        .filter(|(t, s)| after.get(&t.id) != Some(*s))
        .map(|(t, _)| &*t.title)
        .collect();
    let log = |note: &str| {
        crate::history::option(&format!(
            "{}: {} → {}{note}",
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
                assert!(known || step.action == Do::Icon, "{}", tweak.id);
                if step.action == Do::Remove {
                    assert!(step.key.split('\\').count() >= 4, "{}", step.key);
                }
            }
        }
        for tweak in everything() {
            let presets = tweak.presets.iter().flatten();
            for (id, state) in tweak.needs.iter().chain(&tweak.also).chain(presets) {
                let other = everything().iter().find(|t| t.id == *id).expect(id);
                assert!(*state < other.states.len());
            }
        }
        assert_eq!(ids.len(), 220);
    }

    /// Runs the real registry code for every option and state below a test key.
    #[test]
    fn every_state_is_written_and_recognised() {
        std::thread::scope(|scope| {
            for part in 0..4 {
                scope.spawn(move || {
                    for tweak in everything().iter().skip(part).step_by(4) {
                        let area = Area::new(&tweak.id);
                        let hive = &area.0;
                        if tweak.id == TRAY_ICONS {
                            for child in ["1", "2"] {
                                hive.make(&format!(r"{TRAY_KEY}\{child}")).unwrap();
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
    fn this_windows_can_be_read() {
        let now = States::read();
        assert!(all().len() > 150, "{}", all().len());
        assert_eq!(now.0.len(), all().len());
        assert!(
            all()
                .iter()
                .filter(|t| t.toggle)
                .all(|t| now.get(&t.id).is_some())
        );
    }
}
