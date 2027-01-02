//! The power mode of Windows, called an overlay there: values for the processor
//! that lie over those of the active plan.
use crate::Guid;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, Once, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::ERROR_PROC_NOT_FOUND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, POWERBROADCAST_SETTING,
    PowerSettingRegisterNotification, SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RegCloseKey,
    RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};
use windows_sys::core::{GUID, w};

/// Balanced, the mode without values of its own.
pub const NONE: u128 = 0;

pub fn number(id: &GUID) -> u128 {
    (id.data1 as u128) << 96
        | (id.data2 as u128) << 80
        | (id.data3 as u128) << 64
        | u64::from_be_bytes(id.data4) as u128
}
/// The mode as the scheme that holds its values.
pub fn scheme(id: u128) -> Guid {
    let id = GUID::from_u128(id);
    Guid {
        data1: id.data1,
        data2: id.data2,
        data3: id.data3,
        data4: id.data4,
    }
}
fn function(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    // Older versions of Windows do not have these functions.
    unsafe {
        let library = LoadLibraryW(w!("powrprof.dll"));
        if library.is_null() {
            return None;
        }
        GetProcAddress(library, name.as_ptr())
    }
}
fn ask(name: &[u8]) -> Option<u128> {
    type Get = unsafe extern "system" fn(*mut GUID) -> u32;
    let get = function(name)?;
    let mut id = GUID::from_u128(0);
    let code = unsafe { std::mem::transmute::<_, Get>(get)(&mut id) };
    (code == 0).then(|| number(&id))
}
/// The mode that is chosen for the present source, charger or battery.
pub fn chosen() -> Option<u128> {
    ask(b"PowerGetActualOverlayScheme\0")
}
/// The mode that counts now. `NONE` also when the active plan does not use modes.
pub fn effective() -> Option<u128> {
    ask(b"PowerGetEffectiveOverlayScheme\0")
}
/// Changes the mode for the present source and checks it.
pub fn choose(id: u128) -> Result<(), String> {
    type Set = unsafe extern "system" fn(GUID) -> u32;
    let code = match function(b"PowerSetActiveOverlayScheme\0") {
        Some(set) => unsafe { std::mem::transmute::<_, Set>(set)(GUID::from_u128(id)) },
        None => ERROR_PROC_NOT_FOUND,
    };
    if code != 0 {
        return Err(format!(
            "O Windows não mudou o modo de energia · Windows {code}"
        ));
    }
    if chosen() != Some(id) {
        return Err("O Windows não manteve o modo de energia.".into());
    }
    Ok(())
}
/// Whether the mode that counts now gives the processor another least speed or
/// another energy preference than the plan. Only these two belong to every mode.
pub fn replaces(plan: Guid, ac: bool) -> bool {
    let Some(mode) = effective().filter(|mode| *mode != NONE) else {
        return false;
    };
    differs(|over, setting| {
        let from = if over { scheme(mode) } else { plan };
        crate::values::read(from, PROCESSOR.parse().ok()?, setting, ac).ok()
    })
}
/// Bit 0 is the energy saver of Windows 11, bit 1 the older battery saver.
static SAVER: AtomicU32 = AtomicU32::new(0);
static HEARD: AtomicU32 = AtomicU32::new(0);
const SAVERS: [u128; 2] = [
    0x550e8400_e29b_41d4_a716_446655440000,
    0xe00958c0_c213_4ace_ac77_fecced2eeea5,
];

/// The preference that lets the mode of Windows follow the plan. On unless turned off.
pub const FOLLOWS: &str = "WindowsModeFollowsPlan";
const EFFICIENT: u128 = 0x961cc777_2547_4f9d_8174_7d86181b8a7a;
const FAST: u128 = 0xded574b5_45a0_4f42_8737_46345c09c238;
/// The mode that says the same as a plan, by what kind of plan Windows sees in it.
/// A balanced plan gets the mode without values of its own, so that its values count.
fn suited(kind: u32) -> Option<u128> {
    match kind {
        0 => Some(EFFICIENT),
        1 => Some(FAST),
        2 => Some(NONE),
        _ => None,
    }
}
fn wanted(plan: Guid) -> Option<u128> {
    let group = "fea3413e-7e05-4911-9a71-700331f1c294".parse().ok()?;
    let kind = "245d8541-3943-4422-b025-13a784f679b7".parse().ok()?;
    suited(crate::values::read(plan, group, kind, true).ok()?)
}
/// Gives Windows the mode of this plan. True when it had another one.
pub fn align(plan: Guid) -> Result<bool, String> {
    // A Windows without modes has nothing to follow.
    let (Some(wanted), Some(now)) = (wanted(plan), chosen()) else {
        return Ok(false);
    };
    if wanted == now {
        return Ok(false);
    }
    choose(wanted).map(|()| true)
}
/// Whether a balanced plan is about to start. Its mode has to be there first, or
/// Windows would use the values of the old mode for a moment.
pub fn balanced(plan: Guid) -> bool {
    wanted(plan) == Some(NONE)
}
static KEEP: AtomicBool = AtomicBool::new(false);
/// Keeps the mode at the plan from now on, also after a change in Windows itself.
pub fn keep(on: bool) {
    KEEP.store(on, Relaxed);
    look_again();
}
pub fn kept() -> bool {
    KEEP.load(Relaxed)
}
/// Another program may insist on its mode. Five changes in half a minute are enough,
/// then it waits. Takes the time so far of the present half minute and the count.
fn may_change(passed: Duration, count: u32) -> bool {
    passed >= PAUSE || count < 5
}
const PAUSE: Duration = Duration::from_secs(30);
fn keep_aligned(plan: Guid) {
    static TIMES: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    let mut times = TIMES.lock().unwrap_or_else(PoisonError::into_inner);
    let (start, count) = times.unwrap_or((Instant::now(), 0));
    if !may_change(start.elapsed(), count) {
        // Later again, without holding the looks that follow.
        let _ = std::thread::Builder::new().spawn(|| {
            std::thread::sleep(PAUSE);
            look_again();
        });
        return;
    }
    if align(plan) == Ok(true) {
        let fresh = start.elapsed() >= PAUSE;
        *times = Some(if fresh {
            (Instant::now(), 1)
        } else {
            (start, count + 1)
        });
        // Windows needs a moment to use it.
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// What of Windows lies over the active plan now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    Nothing,
    Mode,
    Saver,
}
static OVER: AtomicU32 = AtomicU32::new(0);
static LOOKING: AtomicBool = AtomicBool::new(false);
/// The answer is kept ready, because asking Windows takes up to half a second on
/// a busy PC, too long for a menu. `look_again` keeps it true.
pub fn over() -> Over {
    match OVER.load(Relaxed) {
        1 => Over::Mode,
        2 => Over::Saver,
        _ => Over::Nothing,
    }
}
/// Asks Windows on another thread. Several calls in a row end in one look.
pub fn look_again() {
    if LOOKING.swap(true, Relaxed) {
        return;
    }
    let look = || {
        // Windows reports a change in several steps.
        std::thread::sleep(Duration::from_millis(250));
        LOOKING.store(false, Relaxed);
        // One after the other: a slow look must not cover a later one.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let mut power = SYSTEM_POWER_STATUS::default();
        let known = unsafe { GetSystemPowerStatus(&mut power) } != 0;
        let plan = crate::active_scheme().ok();
        if let Some(plan) = plan.filter(|_| kept()) {
            keep_aligned(plan);
        }
        let over = known
            && matches!(power.ACLineStatus, 0 | 1)
            && plan.is_some_and(|plan| replaces(plan, power.ACLineStatus == 1));
        let state = match over {
            false => 0,
            true if saver() => 2,
            true => 1,
        };
        OVER.store(state, Relaxed);
    };
    if std::thread::Builder::new().spawn(look).is_err() {
        LOOKING.store(false, Relaxed);
    }
}
/// Keeps the answer of `over` ready from now on.
pub fn follow() {
    FOLLOWED.store(true, Relaxed);
    listen();
    look_again();
    // The reports are about values in use. In a plan without modes, or with the energy
    // saver on, another mode changes none, so the place where Windows keeps it is watched.
    let _ = std::thread::Builder::new().spawn(|| {
        while mode_written() {
            look_again();
        }
    });
}
/// Waits until Windows writes its modes or the active plan. False when it cannot wait.
fn mode_written() -> bool {
    let mut key = null_mut();
    unsafe {
        let path = w!(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes");
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, path, 0, KEY_NOTIFY, &mut key) != 0 {
            return false;
        }
        let code = RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_LAST_SET, null_mut(), 0);
        RegCloseKey(key);
        code == 0
    }
}
static FOLLOWED: AtomicBool = AtomicBool::new(false);
/// Nothing but a sign that the values in use changed.
const VALUES: usize = 4;
unsafe extern "system" fn heard(which: *const c_void, kind: u32, data: *const c_void) -> u32 {
    if kind == PBT_POWERSETTINGCHANGE && FOLLOWED.load(Relaxed) {
        look_again();
    }
    if kind == PBT_POWERSETTINGCHANGE && !data.is_null() && which as usize != VALUES {
        let bit = which as usize as u32;
        let on = unsafe {
            let report = data.cast::<POWERBROADCAST_SETTING>();
            (*report).DataLength == 4
                && (&raw const (*report).Data).cast::<u32>().read_unaligned() != 0
        };
        if on {
            SAVER.fetch_or(bit, Relaxed);
        } else {
            SAVER.fetch_and(!bit, Relaxed);
        }
        HEARD.fetch_or(bit, Relaxed);
    }
    0
}
/// Asks Windows to tell about its energy saver, now and at every change.
pub fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let value = |text: &str| text.parse::<Guid>().map(|id| number(&id.windows()));
        let values = [LEAST, PREFERENCE].map(|id| (VALUES, value(id).unwrap_or_default()));
        let savers = [(1, SAVERS[0]), (2, SAVERS[1])];
        for (sign, id) in savers.into_iter().chain(values) {
            // Both stay for as long as the program runs.
            let who = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                Callback: Some(heard),
                Context: sign as *mut c_void,
            }));
            let mut handle = null_mut();
            unsafe {
                PowerSettingRegisterNotification(
                    &GUID::from_u128(id),
                    DEVICE_NOTIFY_CALLBACK,
                    (who as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast(),
                    &mut handle,
                )
            };
        }
    });
}
/// While the energy saver of Windows is on, it decides the mode, whatever is chosen.
pub fn saver() -> bool {
    listen();
    // The first answer takes a moment. A version without it never answers.
    static WAITED: Once = Once::new();
    WAITED.call_once(|| {
        for _ in 0..30 {
            if HEARD.load(Relaxed) & 1 != 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    SAVER.load(Relaxed) != 0
}
const PROCESSOR: &str = "54533251-82be-4824-96c1-47b60b740d00";
const LEAST: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
const PREFERENCE: &str = "36687f9e-e3a5-4dbf-b1dc-15eb381c6863";
fn differs(read: impl Fn(bool, Guid) -> Option<u32>) -> bool {
    [LEAST, PREFERENCE].iter().any(|setting| {
        let Ok(setting) = setting.parse::<Guid>() else {
            return false;
        };
        matches!((read(true, setting), read(false, setting)), (Some(a), Some(b)) if a != b)
    })
}

#[test]
fn a_mode_only_replaces_values_that_are_known_and_different() {
    let least: Guid = LEAST.parse().unwrap();
    assert!(differs(|over, setting| Some(if over && setting == least {
        100
    } else {
        0
    })));
    assert!(!differs(|_, _| Some(45)));
    assert!(
        !differs(|over, _| (!over).then_some(0)),
        "the mode is silent"
    );
    assert!(!differs(|over, _| over.then_some(0)), "the plan is silent");
}
#[test]
fn the_energy_saver_is_heard_and_forgotten_again() {
    #[repr(C)]
    struct Report(GUID, u32, u32);
    let tell = |bit: usize, value: u32| {
        let report = Report(GUID::from_u128(SAVERS[0]), 4, value);
        let data = (&raw const report).cast();
        unsafe { heard(bit as *const c_void, PBT_POWERSETTINGCHANGE, data) };
        SAVER.load(Relaxed)
    };
    // 1 is the standard saver and 2 the one that saves most.
    assert_eq!(tell(1, 1), 1);
    assert_eq!(tell(1, 2), 1);
    assert_eq!(tell(2, 1), 3);
    assert_eq!(tell(1, 0), 2);
    assert_eq!(tell(2, 0), 0);
}
#[test]
fn each_kind_of_plan_has_its_mode() {
    assert_eq!(suited(0), Some(EFFICIENT));
    assert_eq!(suited(1), Some(FAST));
    assert_eq!(suited(2), Some(NONE));
    assert_eq!(suited(7), None, "an unknown kind changes nothing");
}
#[test]
fn a_program_that_insists_does_not_start_an_endless_fight() {
    let soon = Duration::from_secs(3);
    assert!((0..5).all(|count| may_change(soon, count)));
    assert!(!may_change(soon, 5) && !may_change(soon, 50));
    assert!(may_change(PAUSE, 50), "later it tries again");
}
#[test]
fn identifiers_keep_their_bytes() {
    let id = 0xded574b5_45a0_4f42_8737_46345c09c238;
    assert_eq!(number(&GUID::from_u128(id)), id);
    assert_eq!(
        scheme(id).to_string(),
        "ded574b5-45a0-4f42-8737-46345c09c238"
    );
}
