//! The power mode of Windows, called an overlay there: values for the processor
//! that lie over those of the active plan.
use crate::Guid;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, Once, PoisonError};
use std::time::Duration;
use windows_sys::Win32::Foundation::ERROR_PROC_NOT_FOUND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, POWERBROADCAST_SETTING,
    PowerSettingRegisterNotification, SYSTEM_POWER_STATUS,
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
fn identifiers_keep_their_bytes() {
    let id = 0xded574b5_45a0_4f42_8737_46345c09c238;
    assert_eq!(number(&GUID::from_u128(id)), id);
    assert_eq!(
        scheme(id).to_string(),
        "ded574b5-45a0-4f42-8737-46345c09c238"
    );
}
