use super::Event;
use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL, CM_NOTIFY_EVENT_DATA,
    CM_NOTIFY_FILTER, CM_Register_Notification, CM_Unregister_Notification, HCMNOTIFICATION,
};
use windows_sys::Win32::Devices::Display::GUID_DEVINTERFACE_MONITOR;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::{GUID, w};
use winhance_power::overlay::Over;

const WINDOW_CLASS: *const u16 = w!("WinhanceRustResidentV1");
const ICON_MESSAGE: u32 = WM_APP + 1;
const WAKE_MESSAGE: u32 = WM_APP + 2;
const MONITOR_ARRIVED: u32 = WM_APP + 3;
// Active plan, charger and battery percentage. All arrive as notifications.
// The last one is the brightness of the plan in use.
const POWER_EVENTS: [GUID; 4] = [
    GUID::from_u128(0x31f9f286_5084_42fe_b720_2b0264993763),
    GUID::from_u128(0x5d3e9a59_e9d5_4b00_a6bd_ff34ff516548),
    GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1),
    BRIGHTNESS,
];
const BRIGHTNESS: GUID = GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);
fn same_guid(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
thread_local! { static WINDOW_EVENTS: RefCell<Option<Sender<Event>>> = const { RefCell::new(None) }; }

pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub struct Plan {
    pub guid: String,
    pub label: String,
    pub active: bool,
    pub installed: bool,
}

pub enum Selection {
    None,
    Close,
    Open,
    Plan(String),
    /// The values of the plan instead of those of the power mode of Windows.
    PlanValues,
    /// The page of Windows with its energy saver.
    WindowsPower,
    PauseHour,
    Pause,
    Resume,
}

/// Automation entries shown in the menu.
#[derive(Clone, Copy, PartialEq)]
pub enum Automation {
    Off,
    Running,
    Paused,
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
    destroy_icon: bool,
    notifications: [HPOWERNOTIFY; 4],
    tip: String,
    monitor_notification: HCMNOTIFICATION,
    timer: Option<usize>,
    timer_sequence: usize,
    _singleton: Handle,
}

impl Tray {
    pub fn new(executable: &Path, sender: Sender<Event>) -> io::Result<Self> {
        let mutex = unsafe { CreateMutexW(null(), 0, w!("Local\\WinhanceRustResidentV1")) };
        let previous_error = unsafe { GetLastError() };
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        let singleton = Handle(mutex);
        if previous_error == ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Winhance resident is already running",
            ));
        }

        WINDOW_EVENTS.with(|current| current.replace(Some(sender)));
        TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                WINDOW_CLASS,
                w!("Winhance"),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut icon = null_mut();
        let path: Vec<u16> = executable.as_os_str().encode_wide().chain([0]).collect();
        unsafe { ExtractIconExW(path.as_ptr(), 0, null_mut(), &mut icon, 1) };
        let destroy_icon = !icon.is_null();
        if icon.is_null() {
            icon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
        }
        let mut filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            ..Default::default()
        };
        filter.u.DeviceInterface.ClassGuid = GUID_DEVINTERFACE_MONITOR;
        let mut monitor_notification = null_mut();
        unsafe {
            CM_Register_Notification(
                &filter,
                hwnd.cast(),
                Some(monitor_event),
                &mut monitor_notification,
            );
        }
        let tray = Self {
            hwnd,
            icon,
            destroy_icon,
            _singleton: singleton,
            notifications: POWER_EVENTS.map(|event| unsafe {
                RegisterPowerSettingNotification(hwnd, &event, DEVICE_NOTIFY_WINDOW_HANDLE)
            }),
            tip: "Winhance".into(),
            monitor_notification,
            timer: None,
            timer_sequence: 0,
        };
        if tray.notifications[0] == 0 {
            return Err(io::Error::last_os_error());
        }
        if !tray.add_icon() {
            return Err(io::Error::other(
                "Could not add Winhance to the notification area",
            ));
        }
        Ok(tray)
    }

    fn icon_data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: ICON_MESSAGE,
            hIcon: self.icon,
            ..Default::default()
        };
        copy_wide(&self.tip, &mut data.szTip);
        data
    }

    #[cfg(test)]
    pub fn tip(&self) -> &str {
        &self.tip
    }

    pub fn set_tip(&mut self, tip: String) {
        if self.tip != tip {
            self.tip = tip;
            let mut data = self.icon_data();
            data.uFlags = NIF_TIP;
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
    }

    pub fn window_id(&self) -> usize {
        self.hwnd as usize
    }

    pub fn add_icon(&self) -> bool {
        unsafe { Shell_NotifyIconW(NIM_ADD, &self.icon_data()) != 0 }
    }

    pub fn notify(&self, title: &str, message: &str) {
        self.balloon(title, message, NIIF_ERROR);
    }
    fn balloon(&self, title: &str, message: &str, kind: u32) {
        let mut data = self.icon_data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = kind | NIIF_RESPECT_QUIET_TIME;
        copy_wide(title, &mut data.szInfoTitle);
        copy_wide(message, &mut data.szInfo);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    pub fn schedule(&mut self, delay: u32) {
        self.cancel_timer();
        self.timer_sequence = self.timer_sequence.wrapping_add(1).max(1);
        let id = unsafe { SetTimer(self.hwnd, self.timer_sequence, delay, None) };
        self.timer = if id != 0 { Some(id) } else { None };
    }

    pub fn consume_timer(&mut self, id: usize) -> bool {
        if self.timer != Some(id) {
            return false;
        }
        self.cancel_timer();
        true
    }

    pub fn cancel_timer(&mut self) {
        if let Some(id) = self.timer.take() {
            unsafe { KillTimer(self.hwnd, id) };
        }
    }

    pub fn show_menu(
        &self,
        plans: &[Plan],
        pt: bool,
        automation: Automation,
        over: Over,
    ) -> Selection {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return Selection::None;
        }
        fn append(menu: HMENU, flags: u32, id: usize, title: &str) {
            let label: Vec<u16> = title.replace('&', "&&").encode_utf16().chain([0]).collect();
            unsafe { AppendMenuW(menu, flags, id, label.as_ptr()) };
        }
        append(
            menu,
            MF_GRAYED,
            0,
            if pt {
                "Planos de energia"
            } else {
                "Power plans"
            },
        );
        if plans.is_empty() {
            append(
                menu,
                MF_GRAYED,
                0,
                if pt {
                    "Configura os planos no Winhance"
                } else {
                    "Configure plans in Winhance"
                },
            );
        }
        for (index, plan) in plans.iter().enumerate() {
            let mut flags = if plan.active { MF_CHECKED } else { 0 };
            if !plan.installed {
                flags |= MF_GRAYED;
            }
            append(menu, flags, index + 100, &plan.label);
        }
        if over != Over::Nothing {
            append(menu, MF_SEPARATOR, 0, "");
        }
        match over {
            Over::Nothing => {}
            Over::Mode => {
                let text = "O modo do Windows está a anular o plano";
                append(menu, MF_GRAYED, 0, text);
                append(menu, 0, 6, "Usar os valores do plano");
            }
            // Only Windows can turn its energy saver off, so this leads there.
            Over::Saver => {
                append(menu, 0, 7, "Desligar a Poupança de energia do Windows…");
            }
        }
        append(menu, MF_SEPARATOR, 0, "");
        if automation != Automation::Off {
            if automation == Automation::Paused {
                append(menu, 0, 5, "Retomar automação");
            } else {
                append(menu, 0, 3, "Pausar automação durante 1 hora");
                append(menu, 0, 4, "Pausar automação até retomar");
            }
            append(menu, MF_SEPARATOR, 0, "");
        }
        append(
            menu,
            0,
            1,
            if pt {
                "Abrir Winhance"
            } else {
                "Open Winhance"
            },
        );
        append(
            menu,
            0,
            2,
            if pt {
                "Sair do Winhance"
            } else {
                "Exit Winhance"
            },
        );
        let mut point = POINT::default();
        let clicked = unsafe {
            GetCursorPos(&mut point);
            SetForegroundWindow(self.hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            selected
        };
        match clicked {
            1 => Selection::Open,
            2 => Selection::Close,
            3 => Selection::PauseHour,
            4 => Selection::Pause,
            5 => Selection::Resume,
            6 => Selection::PlanValues,
            7 => Selection::WindowsPower,
            100..=102 => plans
                .get((clicked - 100) as usize)
                .filter(|p| p.installed)
                .map_or(Selection::None, |p| Selection::Plan(p.guid.clone())),
            _ => Selection::None,
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.cancel_timer();
        unsafe {
            for notification in self.notifications {
                if notification != 0 {
                    UnregisterPowerSettingNotification(notification);
                }
            }
            if !self.monitor_notification.is_null() {
                CM_Unregister_Notification(self.monitor_notification);
            }
            Shell_NotifyIconW(NIM_DELETE, &self.icon_data());
            DestroyWindow(self.hwnd);
            if self.destroy_icon {
                DestroyIcon(self.icon);
            }
        }
    }
}

pub fn local_app_data() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_LocalAppData)
}

pub fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    let mut path = null_mut();
    let status = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &mut path) };
    if status < 0 || path.is_null() {
        return Err(io::Error::from_raw_os_error(status));
    }
    let mut len = 0;
    unsafe {
        while *path.add(len) != 0 {
            len += 1;
        }
        let dir = OsString::from_wide(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        Ok(PathBuf::from(dir))
    }
}

fn copy_wide(value: &str, target: &mut [u16]) {
    let len = target.len().saturating_sub(1);
    for (out, unit) in target[..len].iter_mut().zip(value.encode_utf16()) {
        *out = unit;
    }
}

pub fn post(sender: &Sender<Event>, hwnd: usize, event: Event) {
    if sender.send(event).is_ok() {
        unsafe { PostMessageW(hwnd as HWND, WAKE_MESSAGE, 0, 0) };
    }
}

unsafe extern "system" fn monitor_event(
    _: HCMNOTIFICATION,
    context: *const std::ffi::c_void,
    action: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL {
        unsafe { PostMessageW(context as HWND, MONITOR_ARRIVED, 0, 0) };
    }
    0
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> isize {
    let event = match message {
        ICON_MESSAGE => match lparam as u32 {
            // One click opens the window, like other icons of Windows.
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => Some(Event::Open),
            WM_RBUTTONUP => Some(Event::Menu),
            _ => return 0,
        },
        m if m == WM_APP + 17 => Some(Event::Edited),
        m if m == WM_APP + 18 => Some(Event::BindingsChanged),
        WM_CLOSE => Some(Event::Close),
        WM_TIMER => Some(Event::Retry(wparam)),
        MONITOR_ARRIVED => Some(Event::MonitorArrived),
        WM_HOTKEY => crate::keys::index_of(wparam).map(Event::Key),
        crate::keys::PRESSED => Some(Event::Key(wparam)),
        crate::watch::FOREGROUND => Some(Event::Foreground(wparam as u32)),
        crate::watch::EXITED => Some(Event::Exited(wparam as u32)),
        WM_POWERBROADCAST if wparam == PBT_APMSUSPEND as usize => Some(Event::Suspended),
        WM_POWERBROADCAST if wparam == PBT_APMRESUMEAUTOMATIC as usize => Some(Event::Resumed),
        WM_POWERBROADCAST
            if wparam == PBT_POWERSETTINGCHANGE as usize
                && lparam != 0
                && same_guid(
                    unsafe { &(*(lparam as *const POWERBROADCAST_SETTING)).PowerSetting },
                    &BRIGHTNESS,
                ) =>
        {
            Some(Event::Brightness)
        }
        // Sample only on Windows notifications. Battery percentage and plan events may
        // arrive alongside the AC/DC event. The resident de-duplicates the source.
        WM_POWERBROADCAST
            if wparam == PBT_POWERSETTINGCHANGE as usize
                || wparam == PBT_APMPOWERSTATUSCHANGE as usize =>
        {
            Some(Event::PowerChanged(super::power_source().0))
        }
        msg if Some(&msg) == TASKBAR_CREATED.get() => Some(Event::TaskbarCreated),
        _ => None,
    };
    if let Some(event) = event {
        WINDOW_EVENTS.with(|current| {
            if let Some(sender) = current.borrow().as_ref() {
                post(sender, hwnd as usize, event);
            }
        });
        return isize::from(message == WM_POWERBROADCAST);
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub(super) fn pump(receiver: Receiver<Event>, resident: &mut super::Resident) -> io::Result<()> {
    let mut msg = MSG::default();
    loop {
        match resident.guard.wait() {
            Ok(true) => {
                if !resident.handle(Event::CpuChanged) {
                    return Ok(());
                }
            }
            Ok(false) => {}
            Err(e) if resident.guard.plan().is_some() => {
                resident.guard.pause();
                crate::history::record(&format!("Proteção da CPU interrompida · {e}"));
            }
            Err(e) => return Err(e),
        }
        // Peek also dispatches synchronous messages. Never block here after a key signal.
        if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe {
                DispatchMessageW(&msg);
            }
        }
        while let Ok(event) = receiver.try_recv() {
            if !resident.handle(event) {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod click_tests {
    use super::*;
    #[test]
    fn one_click_on_the_icon_opens_and_the_right_button_shows_the_menu() {
        let (sender, events) = std::sync::mpsc::channel();
        let before = WINDOW_EVENTS.with(|current| current.replace(Some(sender)));
        for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONUP] {
            unsafe { window_proc(null_mut(), ICON_MESSAGE, 0, message as isize) };
        }
        // A hotkey, the keyboard filter and a hotkey that is not ours.
        for (message, value) in [
            (WM_HOTKEY, 0x104),
            (crate::keys::PRESSED, 11),
            (WM_HOTKEY, 1),
        ] {
            unsafe { window_proc(null_mut(), message, value, 0) };
        }
        WINDOW_EVENTS.with(|current| current.replace(before));
        assert!(matches!(events.try_recv(), Ok(Event::Open)));
        assert!(matches!(events.try_recv(), Ok(Event::Menu)));
        assert!(matches!(events.try_recv(), Ok(Event::Key(4))));
        assert!(matches!(events.try_recv(), Ok(Event::Key(11))));
        assert!(events.try_recv().is_err());
    }
}
