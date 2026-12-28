//! What the keys F1 to F12 do. The tray process owns them, so they also work
//! with the window closed. Keys are registered as Windows hotkeys. Windows keeps
//! F12 for itself, so that key and the locked Windows key need a keyboard filter.
//! The filter looks at those keys only and never stores what is typed.
use serde_json::{Map, Value, json};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::{
    Com::*, IO::DeviceIoControl, LibraryLoader::GetModuleHandleW, Shutdown::LockWorkStation,
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*,
};
use windows_sys::core::w;

pub const KEY: &str = "FunctionKeysV1";
pub const COUNT: usize = 12;
/// Sent by the keyboard filter with the position of the key.
pub const PRESSED: u32 = WM_APP + 6;
const FIRST_ID: i32 = 0x100;
const F12: usize = 11;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Project,
    BrightnessDown,
    BrightnessUp,
    Mute,
    VolumeDown,
    VolumeUp,
    Play,
    Next,
    Previous,
    PrintScreen,
    Snip,
    WindowsKey,
    Touchpad,
    LockPc,
    NextPlan,
    Calculator,
    Claude,
    Nothing,
    /// The full path of a program.
    Open(String),
}
/// Every action with a fixed meaning, in the order of the menu.
pub const ACTIONS: [(Action, &str, &str, &str); 18] = [
    (
        Action::Project,
        "project",
        "Projetar o ecrã (Win+P)",
        "\u{E7F4}",
    ),
    (
        Action::BrightnessDown,
        "brightness-down",
        "Baixar o brilho",
        "\u{E706}",
    ),
    (
        Action::BrightnessUp,
        "brightness-up",
        "Subir o brilho",
        "\u{E706}",
    ),
    (Action::Mute, "mute", "Silenciar", "\u{E74F}"),
    (
        Action::VolumeDown,
        "volume-down",
        "Baixar o volume",
        "\u{E993}",
    ),
    (Action::VolumeUp, "volume-up", "Subir o volume", "\u{E995}"),
    (Action::Play, "play", "Reproduzir / pausa", "\u{E768}"),
    (Action::Previous, "previous", "Faixa anterior", "\u{E892}"),
    (Action::Next, "next", "Faixa seguinte", "\u{E893}"),
    (
        Action::PrintScreen,
        "print-screen",
        "Capturar o ecrã (Print Screen)",
        "\u{E722}",
    ),
    (
        Action::Snip,
        "snip",
        "Recortar o ecrã (Win+Shift+S)",
        "\u{E8C6}",
    ),
    (
        Action::WindowsKey,
        "windows-key",
        "Bloquear / desbloquear a tecla Windows",
        "\u{E72E}",
    ),
    (
        Action::Touchpad,
        "touchpad",
        "Ligar / desligar o painel tátil",
        "\u{EFA5}",
    ),
    (Action::LockPc, "lock-pc", "Bloquear o PC", "\u{E72E}"),
    (
        Action::NextPlan,
        "next-plan",
        "Plano de energia seguinte",
        "\u{E945}",
    ),
    (
        Action::Calculator,
        "calculator",
        "Abrir a Calculadora",
        "\u{E8EF}",
    ),
    (Action::Claude, "claude", "Abrir o Claude", "\u{E8BD}"),
    (Action::Nothing, "nothing", "Não fazer nada", "\u{E711}"),
];
const OPEN: &str = "open:";

impl Action {
    fn row(&self) -> Option<&'static (Action, &'static str, &'static str, &'static str)> {
        ACTIONS.iter().find(|row| row.0 == *self)
    }
    fn parse(text: &str) -> Option<Self> {
        if let Some(path) = text.strip_prefix(OPEN) {
            let full = std::path::Path::new(path).is_absolute();
            let program = path.to_lowercase().ends_with(".exe");
            return (full && program).then(|| Self::Open(path.into()));
        }
        ACTIONS
            .iter()
            .find(|row| row.1 == text)
            .map(|row| row.0.clone())
    }
    fn text(&self) -> String {
        match self {
            Self::Open(path) => format!("{OPEN}{path}"),
            other => other.row().map_or_else(String::new, |row| row.1.into()),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Open(path) => {
                let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
                let name = name.get(..name.len().saturating_sub(4)).unwrap_or(name);
                format!("Abrir {name}")
            }
            other => other.row().map_or_else(String::new, |row| row.2.into()),
        }
    }
    pub fn glyph(&self) -> &'static str {
        self.row().map_or("\u{E8A7}", |row| row.3)
    }
    /// Holding the key down goes on.
    fn repeats(&self) -> bool {
        matches!(
            self,
            Self::BrightnessDown | Self::BrightnessUp | Self::VolumeDown | Self::VolumeUp
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub enabled: bool,
    /// None keeps what the key normally does.
    pub keys: [Option<Action>; COUNT],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            keys: Default::default(),
        }
    }
}
impl Config {
    /// Entries that this version does not know keep the original key.
    pub fn read(data: &Value) -> Self {
        let saved = &data[KEY];
        let key = |i: usize| Action::parse(saved["Keys"][name(i)].as_str()?);
        Self {
            enabled: saved["Enabled"].as_bool().unwrap_or(true),
            keys: std::array::from_fn(key),
        }
    }
    pub fn value(&self) -> Value {
        let keys = self.keys.iter().enumerate();
        let keys: Map<_, _> = keys
            .filter_map(|(i, action)| Some((name(i), Value::String(action.as_ref()?.text()))))
            .collect();
        json!({"Enabled": self.enabled, "Keys": keys})
    }
    /// The usual layout of a laptop.
    pub fn suggestion() -> [Option<Action>; COUNT] {
        use Action::*;
        [
            Some(Project),
            Some(BrightnessDown),
            Some(BrightnessUp),
            None,
            Some(Mute),
            Some(VolumeDown),
            Some(VolumeUp),
            Some(Play),
            Some(PrintScreen),
            Some(WindowsKey),
            Some(Touchpad),
            Some(Claude),
        ]
    }
}
pub fn name(index: usize) -> String {
    format!("F{}", index + 1)
}

/// What the keyboard filter needs to know. It runs for every key, so it stays small.
static TARGET: AtomicUsize = AtomicUsize::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
/// 0 leaves F12 alone, 1 reports it once per press and 2 also while it is held.
static WATCHED: AtomicU8 = AtomicU8::new(0);
static HELD: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
enum Verdict {
    Pass,
    Swallow,
    Report,
}
/// Decides about one key event without looking at any other key.
fn judge(key: u16, down: bool, modified: bool) -> Verdict {
    if matches!(key, VK_LWIN | VK_RWIN) && LOCKED.load(Relaxed) {
        return Verdict::Swallow;
    }
    if key != VK_F12 {
        return Verdict::Pass;
    }
    if !down {
        // The release belongs to the press that was taken.
        let held = HELD.swap(false, Relaxed);
        return if held {
            Verdict::Swallow
        } else {
            Verdict::Pass
        };
    }
    let mode = WATCHED.load(Relaxed);
    if mode == 0 || (modified && !HELD.load(Relaxed)) {
        return Verdict::Pass;
    }
    if HELD.swap(true, Relaxed) && mode == 1 {
        Verdict::Swallow
    } else {
        Verdict::Report
    }
}
unsafe extern "system" fn filter(code: i32, message: usize, data: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 {
            let event = &*(data as *const KBDLLHOOKSTRUCT);
            // Keys that programs send, ours included, are not the keyboard.
            if event.flags & LLKHF_INJECTED == 0 {
                let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let modifiers = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
                let is_f12 = event.vkCode == u32::from(VK_F12);
                let held = |key: &u16| GetAsyncKeyState(i32::from(*key)) < 0;
                let modified = is_f12 && modifiers.iter().any(held);
                match judge(event.vkCode as u16, down, modified) {
                    Verdict::Pass => {}
                    Verdict::Swallow => return 1,
                    Verdict::Report => {
                        PostMessageW(TARGET.load(Relaxed) as HWND, PRESSED, F12, 0);
                        return 1;
                    }
                }
            }
        }
        CallNextHookEx(null_mut(), code, message, data)
    }
}

/// The keys that are in use now. Belongs to the thread of the tray window.
pub struct Keys {
    window: HWND,
    config: Config,
    registered: Vec<i32>,
    /// Keys that another program had when they were asked for.
    refused: Vec<usize>,
    hook: HHOOK,
}
impl Keys {
    pub fn new(window: usize) -> Self {
        Self {
            window: window as HWND,
            config: Config {
                enabled: false,
                keys: Default::default(),
            },
            registered: Vec::new(),
            refused: Vec::new(),
            hook: null_mut(),
        }
    }
    /// Takes the keys. Returns the ones that another program already has.
    pub fn apply(&mut self, config: Config) -> Vec<String> {
        if config == self.config {
            return self.retry();
        }
        self.release();
        self.config = config;
        if !self.config.enabled {
            LOCKED.store(false, Relaxed);
            self.watch();
            return Vec::new();
        }
        let chosen = |index: &usize| self.config.keys[*index].is_some();
        self.refused = (0..COUNT).filter(chosen).collect();
        // Without a key to unlock it, the Windows key must work again.
        if !self.config.keys.contains(&Some(Action::WindowsKey)) {
            LOCKED.store(false, Relaxed);
        }
        self.retry()
    }
    /// Asks again for the keys that are still missing and returns their names.
    pub fn retry(&mut self) -> Vec<String> {
        for index in std::mem::take(&mut self.refused) {
            let Some(action) = &self.config.keys[index] else {
                continue;
            };
            let repeats = action.repeats();
            let taken = if index == F12 {
                WATCHED.store(if repeats { 2 } else { 1 }, Relaxed);
                self.watch()
            } else {
                let id = FIRST_ID + index as i32;
                let once = if repeats { 0 } else { MOD_NOREPEAT };
                let key = u32::from(VK_F1) + index as u32;
                let taken = unsafe { RegisterHotKey(self.window, id, once, key) } != 0;
                if taken {
                    self.registered.push(id);
                }
                taken
            };
            if !taken {
                self.refused.push(index);
            }
        }
        self.watch();
        self.refused.iter().map(|index| name(*index)).collect()
    }
    fn release(&mut self) {
        for id in self.registered.drain(..) {
            unsafe { UnregisterHotKey(self.window, id) };
        }
        self.refused.clear();
        WATCHED.store(0, Relaxed);
        HELD.store(false, Relaxed);
    }
    /// The filter only runs while F12 or the Windows key needs it.
    fn watch(&mut self) -> bool {
        let needed = WATCHED.load(Relaxed) != 0 || LOCKED.load(Relaxed);
        unsafe {
            if needed && self.hook.is_null() {
                TARGET.store(self.window as usize, Relaxed);
                let module = GetModuleHandleW(null());
                self.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(filter), module, 0);
            } else if !needed && !self.hook.is_null() {
                UnhookWindowsHookEx(self.hook);
                self.hook = null_mut();
            }
        }
        !needed || !self.hook.is_null()
    }
    pub fn action(&self, index: usize) -> Option<Action> {
        self.config.keys.get(index).cloned().flatten()
    }
    /// Turns the Windows key off or on again and tells which one it is now.
    pub fn toggle_windows_key(&mut self) -> Result<bool, String> {
        let locked = !LOCKED.load(Relaxed);
        LOCKED.store(locked, Relaxed);
        if self.watch() {
            return Ok(locked);
        }
        LOCKED.store(false, Relaxed);
        Err("O Windows não permitiu bloquear a tecla Windows.".into())
    }
}
impl Drop for Keys {
    fn drop(&mut self) {
        self.release();
        LOCKED.store(false, Relaxed);
        self.watch();
    }
}
/// The tray leaves the last key here, so the window can show that it arrived.
const LAST: *const u16 = w!("WinhanceLastKey");
pub fn remember(window: usize, index: usize) {
    unsafe { SetPropW(window as HWND, LAST, (index + 1) as HANDLE) };
}
pub fn last(window: HWND) -> Option<usize> {
    let value = unsafe { GetPropW(window, LAST) } as usize;
    value.checked_sub(1).filter(|index| *index < COUNT)
}
/// Programs that open from the background stay behind the others. Windows lets
/// the program that got the last input pass that right on.
fn let_others_come_forward() {
    let nothing = INPUT {
        r#type: INPUT_MOUSE,
        ..Default::default()
    };
    unsafe {
        SendInput(1, &nothing, size_of::<INPUT>() as i32);
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// The key that a hotkey message stands for.
pub fn index_of(id: usize) -> Option<usize> {
    id.checked_sub(FIRST_ID as usize).filter(|i| *i < COUNT)
}

/// Keys that an action presses together, in order.
fn combination(action: &Action) -> Option<&'static [u16]> {
    Some(match action {
        Action::Project => &[VK_LWIN, VK_P],
        Action::Mute => &[VK_VOLUME_MUTE],
        Action::VolumeDown => &[VK_VOLUME_DOWN],
        Action::VolumeUp => &[VK_VOLUME_UP],
        Action::Play => &[VK_MEDIA_PLAY_PAUSE],
        Action::Next => &[VK_MEDIA_NEXT_TRACK],
        Action::Previous => &[VK_MEDIA_PREV_TRACK],
        Action::PrintScreen => &[VK_SNAPSHOT],
        Action::Snip => &[VK_LWIN, VK_SHIFT, VK_S],
        // The combination that touchpad keys of laptops send.
        Action::Touchpad => &[VK_CONTROL, VK_LWIN, VK_F24],
        _ => return None,
    })
}
fn press(keys: &[u16]) -> Result<(), String> {
    let event = |key: u16, up: bool| {
        let single = matches!(key, VK_CONTROL | VK_SHIFT | VK_P | VK_S | VK_F24);
        let extended = if single { 0 } else { KEYEVENTF_EXTENDEDKEY };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: extended | if up { KEYEVENTF_KEYUP } else { 0 },
                    ..Default::default()
                },
            },
        }
    };
    let down = keys.iter().map(|key| event(*key, false));
    let up = keys.iter().rev().map(|key| event(*key, true));
    let all: Vec<INPUT> = down.chain(up).collect();
    let size = size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(all.len() as u32, all.as_ptr(), size) };
    if sent as usize == all.len() {
        Ok(())
    } else {
        Err("O Windows não aceitou a tecla.".into())
    }
}

/// The next level that Windows offers, about ten steps away.
fn next_level(levels: &[u8], now: u8, up: bool) -> Option<u8> {
    let mut levels = levels.to_vec();
    levels.sort_unstable();
    if up {
        let wanted = now.saturating_add(10);
        let found = levels.iter().find(|level| **level >= wanted);
        found.or(levels.last()).copied()
    } else {
        let wanted = now.saturating_sub(10);
        let found = levels.iter().rev().find(|level| **level <= wanted);
        found.or(levels.first()).copied()
    }
}
struct Panel(HANDLE);
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// The built-in screen. Windows offers no such device for other screens.
impl Panel {
    const LEVELS: u32 = 0x230494;
    const NOW: u32 = 0x230498;
    const SET: u32 = 0x23049C;

    fn open() -> Option<Self> {
        let access = GENERIC_READ | GENERIC_WRITE;
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let name = w!("\\\\.\\LCD");
        let none = null_mut();
        let handle = unsafe { CreateFileW(name, access, share, null(), OPEN_EXISTING, 0, none) };
        (handle != INVALID_HANDLE_VALUE).then_some(Self(handle))
    }
    fn ask(&self, code: u32, input: &[u8]) -> Option<Vec<u8>> {
        let mut answer = vec![0u8; 256];
        let mut size = 0;
        let done = unsafe {
            DeviceIoControl(
                self.0,
                code,
                input.as_ptr().cast(),
                input.len() as u32,
                answer.as_mut_ptr().cast(),
                256,
                &mut size,
                null_mut(),
            )
        };
        answer.truncate(size as usize);
        (done != 0).then_some(answer)
    }
    /// Charger or battery, and the brightness in use.
    fn now(&self) -> Option<(u8, u8)> {
        match self.ask(Self::NOW, &[])?[..] {
            [1, charger, _] => Some((1, charger)),
            [source, _, battery] => Some((source, battery)),
            _ => None,
        }
    }
    fn set(&self, source: u8, level: u8) -> bool {
        self.ask(Self::SET, &[source, level, level]).is_some()
    }
}
fn brightness(up: bool) -> Result<(), String> {
    // Two quick presses must not read the same starting point.
    static ONE: Mutex<()> = Mutex::new(());
    let _guard = ONE.lock();
    let change = || {
        let panel = Panel::open()?;
        let levels = panel.ask(Panel::LEVELS, &[])?;
        let (source, now) = panel.now()?;
        let next = next_level(&levels, now, up)?;
        (next == now || panel.set(source, next)).then_some(())
    };
    change().ok_or("Este ecrã não deixa mudar o brilho a partir do Windows.".into())
}

fn open(target: &str, folder: Option<&str>) -> Result<(), String> {
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let file = wide(target);
    let folder = folder.map(wide);
    let folder = folder.as_ref().map_or(null(), |folder| folder.as_ptr());
    let_others_come_forward();
    let code = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let verb = w!("open");
        ShellExecuteW(
            null_mut(),
            verb,
            file.as_ptr(),
            null(),
            folder,
            SW_SHOWNORMAL,
        ) as usize
    };
    if code > 32 {
        Ok(())
    } else {
        Err(format!("Não foi possível abrir {target} · Windows {code}"))
    }
}

/// The main window of the Claude app, if it is open. Other programs, such as a
/// browser with a page about Claude, do not count.
unsafe extern "system" fn find_claude(window: HWND, found: isize) -> i32 {
    unsafe {
        if IsWindowVisible(window) == 0
            || GetWindowTextLengthW(window) == 0
            || !GetWindow(window, GW_OWNER).is_null()
        {
            return 1;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        let path = crate::watch::process_path(process).unwrap_or_default();
        if is_claude(&path) {
            *(found as *mut HWND) = window;
            return 0;
        }
        1
    }
}
fn is_claude(path: &str) -> bool {
    let path = path.to_lowercase();
    path.contains(r"\windowsapps\claude_") && path.ends_with(r"\claude.exe")
}
/// Brings an open Claude window to the front. Only the program that got the key
/// may do that, so Claude cannot do it by itself.
fn show_claude() -> bool {
    let mut window: HWND = null_mut();
    unsafe {
        EnumWindows(Some(find_claude), &mut window as *mut HWND as isize);
        if window.is_null() {
            return false;
        }
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        let_others_come_forward();
        SetForegroundWindow(window) != 0
    }
}

/// Runs on its own thread. The plan and the Windows key belong to the tray.
pub fn perform(action: &Action) -> Result<(), String> {
    if let Some(keys) = combination(action) {
        return press(keys);
    }
    match action {
        Action::BrightnessDown => brightness(false),
        Action::BrightnessUp => brightness(true),
        Action::LockPc => match unsafe { LockWorkStation() } {
            0 => Err("O Windows não permitiu bloquear o PC.".into()),
            _ => Ok(()),
        },
        Action::Calculator => open("calc.exe", None),
        Action::Claude if show_claude() => Ok(()),
        Action::Claude => open(r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude", None)
            .or_else(|_| open("claude://", None))
            .map_err(|_| "O Claude não está instalado neste PC.".into()),
        Action::Open(path) => {
            if !std::path::Path::new(path).is_file() {
                return Err(format!("O programa já não existe: {path}"));
            }
            open(path, path.rsplit_once('\\').map(|parts| parts.0))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The filter has one state for the whole program.
    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn choices_are_saved_and_unknown_ones_keep_the_original_key() {
        assert_eq!(Config::read(&json!({})), Config::default());
        let mut config = Config {
            enabled: false,
            keys: Config::suggestion(),
        };
        config.keys[3] = Some(Action::Open(r"C:\Jogos\Jogo.exe".into()));
        let saved = json!({ KEY: config.value() });
        assert_eq!(Config::read(&saved), config);
        for bad in ["other", "open:jogo.exe", r"open:C:\a.bat", "open:", ""] {
            let data = json!({ KEY: {"Keys": {"F1": bad, "F2": "mute"}} });
            let read = Config::read(&data);
            assert_eq!((&read.keys[0], &read.keys[1]), (&None, &Some(Action::Mute)));
        }
        assert_eq!(config.keys[3].as_ref().unwrap().label(), "Abrir Jogo");
    }
    #[test]
    fn every_action_has_one_name_and_a_way_to_run() {
        let mut names = std::collections::HashSet::new();
        for (action, id, label, glyph) in &ACTIONS {
            assert!(names.insert(id) && !label.is_empty() && !glyph.is_empty());
            assert_eq!(Action::parse(id).as_ref(), Some(action));
        }
        assert_eq!(index_of(FIRST_ID as usize + 11), Some(11));
        assert_eq!(
            (index_of(5), index_of(FIRST_ID as usize + 12)),
            (None, None)
        );
    }
    #[test]
    fn brightness_moves_in_steps_that_the_screen_offers() {
        let all: Vec<u8> = (0..=100).collect();
        assert_eq!(next_level(&all, 77, true), Some(87));
        assert_eq!(next_level(&all, 95, true), Some(100));
        assert_eq!(next_level(&all, 4, false), Some(0));
        let few = [100, 0, 25, 50, 75];
        assert_eq!(next_level(&few, 50, true), Some(75));
        assert_eq!(next_level(&few, 50, false), Some(25));
        assert_eq!(next_level(&[], 50, false), None);
    }
    #[test]
    fn the_filter_only_takes_f12_and_a_locked_windows_key() {
        let _alone = ALONE.lock();
        const A: u16 = 65;
        assert_eq!(judge(VK_F12, true, false), Verdict::Pass);
        WATCHED.store(1, Relaxed);
        assert_eq!(judge(VK_F12, true, true), Verdict::Pass, "Ctrl+F12 stays");
        assert_eq!(judge(VK_F12, false, true), Verdict::Pass);
        assert_eq!(judge(VK_F12, true, false), Verdict::Report);
        assert_eq!(judge(VK_F12, true, false), Verdict::Swallow, "held down");
        assert_eq!(judge(VK_F12, false, false), Verdict::Swallow);
        WATCHED.store(2, Relaxed);
        assert_eq!(judge(VK_F12, true, false), Verdict::Report);
        assert_eq!(judge(VK_F12, true, false), Verdict::Report);
        assert_eq!(judge(VK_F12, false, false), Verdict::Swallow);
        for key in [A, VK_F1, VK_LWIN] {
            assert_eq!(judge(key, true, false), Verdict::Pass);
        }
        LOCKED.store(true, Relaxed);
        assert_eq!(judge(VK_LWIN, true, false), Verdict::Swallow);
        assert_eq!(judge(VK_RWIN, false, false), Verdict::Swallow);
        assert_eq!(judge(A, true, false), Verdict::Pass);
        LOCKED.store(false, Relaxed);
        WATCHED.store(0, Relaxed);
        // The filter exists only while one of the two needs it.
        let mut keys = Keys::new(0);
        let mut config = Config::default();
        config.keys[F12] = Some(Action::Nothing);
        assert!(keys.apply(config).is_empty() && !keys.hook.is_null());
        assert!(keys.apply(Config::default()).is_empty() && keys.hook.is_null());
        assert_eq!(keys.toggle_windows_key(), Ok(true));
        assert!(!keys.hook.is_null());
        assert_eq!(keys.toggle_windows_key(), Ok(false));
        assert!(keys.hook.is_null());
    }
    /// Takes two real keys for a moment and gives them back.
    #[test]
    fn keys_are_taken_only_while_they_are_in_use() {
        let _alone = ALONE.lock();
        let free = || unsafe {
            let free = RegisterHotKey(null_mut(), 7, MOD_NOREPEAT, u32::from(VK_F9)) != 0;
            UnregisterHotKey(null_mut(), 7);
            free
        };
        if !free() {
            return;
        }
        let with = |index: usize| {
            let mut config = Config::default();
            config.keys[index] = Some(Action::Nothing);
            config
        };
        let mut keys = Keys::new(0);
        assert!(keys.apply(with(8)).is_empty());
        assert!(
            !free() && keys.hook.is_null(),
            "no filter for an ordinary key"
        );
        assert_eq!(keys.action(8), Some(Action::Nothing));
        assert!(
            keys.apply(Config {
                enabled: false,
                ..with(8)
            })
            .is_empty()
        );
        assert!(free());
        assert!(keys.apply(with(8)).is_empty());
        drop(keys);
        assert!(free());
        unsafe { RegisterHotKey(null_mut(), 7, MOD_NOREPEAT, u32::from(VK_F9)) };
        let mut late = Keys::new(0);
        assert_eq!(late.apply(with(8)), ["F9"]);
        assert_eq!(late.apply(with(8)), ["F9"], "still taken");
        unsafe { UnregisterHotKey(null_mut(), 7) };
        assert!(
            late.retry().is_empty() && !free(),
            "taken as soon as it is free"
        );
    }
    #[test]
    fn only_the_claude_app_counts_as_claude() {
        let app = r"C:\Program Files\WindowsApps\Claude_1.2.3_x64__pzs8sxrjxfjjc\app\Claude.exe";
        assert!(is_claude(app));
        for other in [r"C:\Users\a\claude-code\claude.exe", r"C:\chrome.exe", ""] {
            assert!(!is_claude(other));
        }
    }
    /// F20 is on almost no keyboard. The hotkey exists for a moment only.
    #[test]
    fn a_sent_key_arrives_as_a_hotkey() {
        unsafe {
            if RegisterHotKey(null_mut(), 1, MOD_NOREPEAT, u32::from(VK_F20)) == 0 {
                return;
            }
            let sent = press(&[VK_F20]);
            let mut msg = MSG::default();
            let mut found = false;
            for _ in 0..100 {
                found |= PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0;
                if found {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            UnregisterHotKey(null_mut(), 1);
            // A locked session takes no keys.
            assert!(sent.is_err() || (found && msg.wParam == 1));
        }
    }
    /// Opens Claude the way a key press does and tells which window is in front.
    #[test]
    #[ignore = "opens Claude on this PC"]
    fn claude_comes_to_the_front() {
        unsafe {
            assert_ne!(
                RegisterHotKey(null_mut(), 1, MOD_NOREPEAT, u32::from(VK_F20)),
                0
            );
            press(&[VK_F20]).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY) == 0 {}
            UnregisterHotKey(null_mut(), 1);
            let front = || {
                let mut title = [0u16; 80];
                let length = GetWindowTextW(GetForegroundWindow(), title.as_mut_ptr(), 80);
                String::from_utf16_lossy(&title[..length.max(0) as usize])
            };
            println!("before: {}", front());
            let run = || perform(&Action::Claude);
            std::thread::spawn(run).join().unwrap().unwrap();
            std::thread::sleep(std::time::Duration::from_secs(2));
            println!("after: {}", front());
        }
    }
    /// Sets the brightness that is already in use, so nothing changes.
    #[test]
    fn a_built_in_screen_accepts_its_own_brightness() {
        let Some(panel) = Panel::open() else { return };
        let Some((source, level)) = panel.now() else {
            return;
        };
        assert!(panel.set(source, level));
        assert_eq!(panel.now(), Some((source, level)));
    }
}
