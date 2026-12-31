//! The power mode of Windows. It lies over the active plan, and its values for
//! the processor count instead of those of the plan.
use crate::editor::Setting;
use crate::power;
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Power::{POWERBROADCAST_SETTING, RegisterPowerSettingNotification};
use windows_sys::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
use winhance_power::overlay;

/// The names are those of the Windows settings.
pub const CHOICES: [(&str, u128); 3] = [
    (
        "Melhor eficiência energética",
        0x961cc777_2547_4f9d_8174_7d86181b8a7a,
    ),
    (PLAN, 0),
    ("Melhor desempenho", 0xded574b5_45a0_4f42_8737_46345c09c238),
];
/// Without a mode of its own, Windows uses the values of the plan.
const PLAN: &str = "Equilibrado";
pub const PLAN_VALUES: usize = 1;

/// Windows reports these values as they are in the plans. Others use another
/// numbering in the report, so they cannot be compared.
const WATCHED: [&str; 6] = [
    "processor-min-state",
    "processor-max-state",
    "processor-energy-performance-preference",
    "processor-performance-boost-mode",
    "processor-core-parking-min-cores",
    "processor-core-parking-max-cores",
];
pub fn watched(id: &str) -> bool {
    WATCHED.contains(&id)
}

/// What Windows said last about each value in use.
static IN_USE: Mutex<BTreeMap<&'static str, u32>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    id: u128,
    /// The mode that counts now. None of its own, so 0, when the plan has no modes.
    over: u128,
    /// The energy saver of Windows decides, not the chosen mode.
    pub saver: bool,
    /// Windows keeps one mode for the charger and one for the battery.
    pub ac: bool,
    values: BTreeMap<&'static str, u32>,
    in_use: BTreeMap<&'static str, u32>,
}

/// Only the chosen mode. Windows takes a fifth of a second to say which one counts,
/// too long for a window that is opening.
pub fn chosen(ac: Option<bool>) -> Option<Mode> {
    Some(Mode {
        id: overlay::chosen()?,
        over: overlay::NONE,
        saver: false,
        ac: ac?,
        values: BTreeMap::new(),
        in_use: BTreeMap::new(),
    })
}
/// None when this Windows has no power mode or the source is not known.
pub fn read(ac: Option<bool>, battery: bool) -> Option<Mode> {
    let ac = ac?;
    let id = overlay::chosen()?;
    let over = overlay::effective()?;
    let mut values = BTreeMap::new();
    if over != 0 {
        let plan = overlay::scheme(over);
        for name in WATCHED {
            let entry = crate::catalog::find(name)?;
            if let Some(value) = power::read_setting(plan, entry, battery).and_then(|s| s.side(ac))
            {
                values.insert(name, value);
            }
        }
    }
    let in_use = IN_USE.lock().map(|known| known.clone()).unwrap_or_default();
    Some(Mode {
        id,
        over,
        saver: overlay::saver(),
        ac,
        values,
        in_use,
    })
}
impl Mode {
    pub fn choice(&self) -> Option<usize> {
        CHOICES.iter().position(|(_, id)| *id == self.id)
    }
    pub fn name(&self) -> &'static str {
        self.choice().map_or("Outro", |index| CHOICES[index].0)
    }
    /// Values of the plan that do not count now. Only what Windows itself
    /// reports, and only when it is the value of the mode.
    pub fn replaced(&self, plan: &[Setting]) -> Vec<String> {
        if self.over == 0 {
            return Vec::new();
        }
        plan.iter()
            .filter_map(|setting| {
                let own = setting.side(self.ac)?;
                let now = *self.in_use.get(setting.id)?;
                (now != own && self.values.get(setting.id) == Some(&now)).then(|| {
                    format!(
                        "{}: o plano tem {}, em uso está {}",
                        setting.title,
                        setting.label(Some(own)),
                        setting.label(Some(now))
                    )
                })
            })
            .collect()
    }
    /// The values in use that Windows reported until now.
    pub fn take_reports(&mut self) {
        if let Ok(known) = IN_USE.lock() {
            self.in_use = known.clone();
        }
    }
    #[cfg(test)]
    pub fn pretend_lost(&mut self, saver: bool) {
        self.pretend(0);
        self.saver = saver;
        self.values = [(WATCHED[0], 5)].into();
        self.in_use = self.values.clone();
    }
    /// Only for off-screen checks. Nothing is written.
    pub fn pretend(&mut self, index: usize) {
        self.id = CHOICES[index].1;
        self.over = self.id;
        self.saver = false;
    }
}

/// Windows then sends the value in use now and every later one.
pub fn watch(window: HWND) {
    overlay::listen();
    for id in WATCHED {
        if let Some(setting) = power::setting_id(id) {
            unsafe {
                RegisterPowerSettingNotification(
                    window as _,
                    &setting.windows(),
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                );
            }
        }
    }
}
/// True when one of the watched values is another one now.
///
/// # Safety
/// `data` is the lParam of a PBT_POWERSETTINGCHANGE message.
pub unsafe fn seen(data: isize) -> bool {
    let (id, value) = unsafe {
        let report = data as *const POWERBROADCAST_SETTING;
        if report.is_null() || (*report).DataLength != 4 {
            return false;
        }
        let value = (&raw const (*report).Data).cast::<u32>().read_unaligned();
        (overlay::number(&(*report).PowerSetting), value)
    };
    let same = |name: &&&str| {
        power::setting_id(name).is_some_and(|setting| overlay::number(&setting.windows()) == id)
    };
    let Some(name) = WATCHED.iter().find(same) else {
        return false;
    };
    IN_USE
        .lock()
        .is_ok_and(|mut known| known.insert(name, value) != Some(value))
}

/// Changes the mode for the present source, charger or battery, and checks it.
pub fn set(index: usize) -> Result<(), String> {
    overlay::choose(CHOICES[index].1)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setting(id: &'static str, ac: u32, dc: u32) -> Setting {
        Setting {
            id,
            title: "Valor",
            ac: Some(ac),
            dc: Some(dc),
            modes: vec![],
        }
    }
    #[test]
    fn only_values_that_windows_took_from_the_mode_are_named() {
        let (min, max) = (WATCHED[0], WATCHED[1]);
        let mut mode = Mode {
            id: CHOICES[2].1,
            over: CHOICES[2].1,
            saver: false,
            ac: true,
            values: [(min, 100), (max, 100)].into(),
            in_use: [(min, 100), (max, 100)].into(),
        };
        let plan = [setting(min, 0, 0), setting(max, 100, 100)];
        assert_eq!(
            mode.replaced(&plan),
            ["Valor: o plano tem 0%, em uso está 100%"]
        );
        // Another value than that of the mode has another reason.
        mode.in_use.insert(min, 5);
        assert!(mode.replaced(&plan).is_empty());
        // Nothing is said about what Windows did not report.
        mode.in_use.clear();
        assert!(mode.replaced(&plan).is_empty());
        // Balanced has no values of its own.
        mode.in_use.insert(min, 100);
        assert_eq!(mode.replaced(&plan).len(), 1);
        mode.pretend(PLAN_VALUES);
        assert!(mode.replaced(&plan).is_empty() && mode.name() == PLAN);
        // The other side of the plan is compared on battery.
        mode.pretend(2);
        mode.ac = false;
        assert_eq!(mode.replaced(&[setting(min, 100, 0)]).len(), 1);
        assert!(mode.replaced(&[setting(min, 0, 100)]).is_empty());
    }
    #[test]
    fn every_watched_value_is_known_to_windows() {
        assert!(WATCHED.iter().all(|id| power::setting_id(id).is_some()));
    }
}
