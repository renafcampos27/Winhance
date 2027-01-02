//! What Windows and the saved preferences say right now.
use crate::automation::Config;
use crate::editor::Setting;
use crate::runtime::flyout::Symbol;
use crate::saver::Saver;
use crate::{catalog, mode, options, power, preferences::Preferences, system, tweaks};
use std::collections::HashMap;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use winhance_power::{Guid, active_scheme, display, visit_plans};

type Saved = HashMap<(String, bool), u32>;

#[derive(Clone)]
pub struct Plan {
    pub id: Guid,
    pub name: String,
    pub min: [Option<u32>; 2],
    pub max: [Option<u32>; 2],
    /// Processor settings whose Windows value differs from the saved one.
    pub drift: Vec<String>,
    pub has_profile: bool,
    pub rates: Vec<(String, u32)>,
    pub symbol: Symbol,
    /// Windows sees it as a plan that saves energy.
    pub saving: bool,
    /// Values that the power mode of Windows can replace.
    pub under_mode: Vec<Setting>,
}
#[derive(Clone)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub size: (u32, u32),
    pub hertz: u32,
    pub rates: Vec<u32>,
}
pub struct Snapshot {
    pub active: Option<Guid>,
    pub plans: Vec<Plan>,
    /// The plan shown on the Energia and Processador pages.
    pub editing: Option<Guid>,
    pub settings: Vec<Setting>,
    /// What Windows starts with in a plan of that kind.
    pub defaults: power::Defaults,
    pub saved: Saved,
    pub system: Vec<system::State>,
    /// Privacy and Customize options.
    pub tweaks: tweaks::States,
    pub screens: Vec<Screen>,
    pub battery: bool,
    /// The power mode of Windows, where there is one.
    pub mode: Option<mode::Mode>,
    /// The energy saver of Windows in the plan shown on the page Energia.
    pub saver: Saver,
    /// The processor chooses its speed by itself in that plan.
    pub self_driven: bool,
    pub source: String,
    pub prefs: Preferences,
    pub rules: Result<Config, String>,
}

/// Saved values that Windows no longer has, as text for each side. The value
/// of Windows comes first, because that is the one that is wrong.
pub fn difference(setting: &Setting, saved: &Saved) -> Option<String> {
    let mut parts = Vec::new();
    for (ac, name) in [(true, "corrente"), (false, "bateria")] {
        if let Some(&old) = saved.get(&(setting.id.to_owned(), ac))
            && let Some(now) = setting.side(ac)
            && now != old
        {
            parts.push((name, old, now));
        }
    }
    let describe = |name: &str, old: u32, now: u32| {
        format!(
            "o Windows tem {} e o valor guardado é {} ({name})",
            setting.label(Some(now)),
            setting.label(Some(old))
        )
    };
    match parts.as_slice() {
        [] => None,
        [(_, a, b), (_, c, d)] if a == c && b == d => Some(describe("corrente e bateria", *a, *b)),
        _ => Some(
            parts
                .into_iter()
                .map(|(name, old, now)| describe(name, old, now))
                .collect::<Vec<_>>()
                .join("  /  "),
        ),
    }
}

fn read_plan(id: Guid, name: String, prefs: &Preferences, battery: bool) -> Plan {
    let saved = power::saved(prefs, id).unwrap_or_default();
    let mut plan = Plan {
        id,
        name,
        min: [None; 2],
        max: [None; 2],
        drift: vec![],
        has_profile: !saved.is_empty(),
        rates: options::saved_rates(prefs, id),
        symbol: Symbol::of_plan(power::personality(id)),
        saving: power::personality(id) == Some(0),
        under_mode: vec![],
    };
    for entry in catalog::per_plan().filter(|entry| entry.processor()) {
        let Some(setting) = power::read_setting(id, entry, battery) else {
            continue;
        };
        match setting.id {
            "processor-min-state" => plan.min = [setting.ac, setting.dc],
            "processor-max-state" => plan.max = [setting.ac, setting.dc],
            _ => {}
        }
        if let Some(values) = difference(&setting, &saved) {
            plan.drift.push(format!("{}: {values}", setting.title));
        }
        if mode::watched(setting.id) {
            plan.under_mode.push(setting);
        }
    }
    plan
}

/// The plans of the icon menu come first, in the order of the plan key. The
/// others keep the order of Windows. The active plan does not move.
fn place(prefs: &Preferences, plan: Guid) -> usize {
    let slots = prefs.data["TrayPowerPlanGuids"].as_array();
    let same = |slot: &serde_json::Value| {
        slot.as_str().and_then(|id| id.parse::<Guid>().ok()) == Some(plan)
    };
    slots
        .and_then(|slots| slots.iter().take(3).position(same))
        .unwrap_or(usize::MAX)
}

fn read_screens() -> Vec<Screen> {
    let found = display::screens();
    let ids: Vec<_> = found
        .iter()
        .map(|screen| (screen.monitor.clone(), screen.label.clone()))
        .collect();
    found
        .into_iter()
        .zip(winhance_power::panel::names(&ids))
        .map(|(screen, name)| Screen {
            rates: crate::display::rates(&screen),
            id: screen.monitor,
            name,
            size: (screen.mode.dmPelsWidth, screen.mode.dmPelsHeight),
            hertz: screen.mode.dmDisplayFrequency,
        })
        .collect()
}

/// True with the charger, false on battery.
pub fn charger() -> Option<bool> {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    match status.ACLineStatus {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}
/// Whether Windows has other processor values than those saved for the plan.
pub fn drifted(plan: Guid) -> bool {
    let prefs = options::read_prefs();
    let battery = power::battery_present();
    !read_plan(plan, String::new(), &prefs, battery)
        .drift
        .is_empty()
}

pub fn power_source() -> String {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return String::new();
    }
    let state = match status.ACLineStatus {
        1 => "Ligado à corrente",
        0 => "Na bateria",
        _ => return String::new(),
    };
    if status.BatteryLifePercent <= 100 {
        format!("{state} · Bateria a {}%", status.BatteryLifePercent)
    } else {
        state.into()
    }
}

impl Snapshot {
    /// Screens are slow to list, so callers pass the known ones when they can.
    /// The independent readings run side by side.
    pub fn capture(editing: Option<Guid>, screens: Option<Vec<Screen>>) -> Self {
        let mode = || mode::read(charger(), power::battery_present());
        Self::gather(editing, screens, mode)
    }
    /// For the thread of the window. The power mode is slow to ask, so the known one
    /// stays. Windows tells when it changes, and then everything is read again.
    pub fn capture_now(
        editing: Option<Guid>,
        screens: Option<Vec<Screen>>,
        mode: Option<mode::Mode>,
    ) -> Self {
        Self::gather(editing, screens, || mode)
    }
    fn gather(
        editing: Option<Guid>,
        screens: Option<Vec<Screen>>,
        mode: impl FnOnce() -> Option<mode::Mode>,
    ) -> Self {
        std::thread::scope(|scope| {
            let tweaks = scope.spawn(tweaks::States::read);
            let screens = scope.spawn(|| screens.unwrap_or_else(read_screens));
            let mut now = Self::power(editing);
            now.mode = mode();
            now.tweaks = tweaks.join().unwrap_or_default();
            now.screens = screens.join().unwrap_or_default();
            now
        })
    }
    /// Everything except the screens and the Windows options.
    fn power(editing: Option<Guid>) -> Self {
        let prefs = options::read_prefs();
        let battery = power::battery_present();
        let active = active_scheme().ok();
        let mut names = Vec::new();
        visit_plans(|id, name, _| {
            let name = if name.is_empty() {
                id.to_string()
            } else {
                String::from_utf16_lossy(name)
            };
            names.push((*id, name));
            true
        });
        names.sort_by_key(|(id, _)| place(&prefs, *id));
        let editing = editing
            .filter(|id| names.iter().any(|(known, _)| known == id))
            .or(active);
        let plans = names
            .into_iter()
            .map(|(id, name)| read_plan(id, name, &prefs, battery))
            .collect();
        Self {
            active,
            plans,
            editing,
            settings: editing.map(power::fields).unwrap_or_default(),
            defaults: editing.map(power::defaults).unwrap_or_default(),
            saved: editing
                .and_then(|id| power::saved(&prefs, id).ok())
                .unwrap_or_default(),
            screens: Vec::new(),
            battery,
            mode: None,
            saver: editing.map(Saver::read).unwrap_or_default(),
            self_driven: editing.is_some_and(power::self_driven),
            source: power_source(),
            system: system::read(),
            tweaks: Default::default(),
            rules: Config::read(&prefs.data),
            prefs,
        }
    }
    pub fn plan(&self, id: Guid) -> Option<&Plan> {
        self.plans.iter().find(|plan| plan.id == id)
    }
    pub fn plan_name(&self, id: Option<&str>) -> Option<String> {
        let id: Guid = id?.parse().ok()?;
        Some(
            self.plan(id)
                .map_or_else(|| "Plano em falta".into(), |plan| plan.name.clone()),
        )
    }
}

#[test]
fn plans_keep_the_order_of_the_key_whatever_is_active() {
    let id = |n: u8| format!("{n}81b4222-f694-41f0-9685-ff5bb260df2e");
    let mut prefs = Preferences::default();
    prefs.data = serde_json::json!({"TrayPowerPlanGuids": [id(3), id(1).to_uppercase(), id(2)]});
    let mut plans: Vec<u8> = vec![5, 1, 2, 4, 3];
    plans.sort_by_key(|n| place(&prefs, id(*n).parse().unwrap()));
    assert_eq!(plans, [3, 1, 2, 5, 4]);
    prefs.data = serde_json::Value::Null;
    plans.sort_by_key(|n| place(&prefs, id(*n).parse().unwrap()));
    assert_eq!(plans, [3, 1, 2, 5, 4]);
}

#[test]
fn difference_names_only_the_side_that_changed() {
    let setting = Setting {
        id: "processor-min-state",
        title: "CPU",
        ac: Some(5),
        dc: Some(0),
        modes: vec![],
    };
    let saved = |ac, dc| {
        HashMap::from([
            ((setting.id.to_owned(), true), ac),
            ((setting.id.to_owned(), false), dc),
        ])
    };
    assert_eq!(
        difference(&setting, &saved(0, 0)).unwrap(),
        "o Windows tem 5% e o valor guardado é 0% (corrente)"
    );
    assert_eq!(
        difference(&setting, &saved(0, 10)).unwrap(),
        "o Windows tem 5% e o valor guardado é 0% (corrente)  /  \
         o Windows tem 0% e o valor guardado é 10% (bateria)"
    );
    assert_eq!(difference(&setting, &saved(5, 0)), None);
    assert_eq!(difference(&setting, &HashMap::new()), None);
    let mut both = setting.clone();
    both.dc = Some(5);
    assert_eq!(
        difference(&both, &saved(0, 0)).unwrap(),
        "o Windows tem 5% e o valor guardado é 0% (corrente e bateria)"
    );
    both.dc = None;
    assert_eq!(difference(&both, &saved(5, 0)), None);
}

/// Prints how long each part of a reading takes. Run by hand with --release.
#[test]
#[ignore = "measurement"]
fn print_times() {
    fn time<T>(name: &str, run: impl Fn() -> T) -> T {
        let mut all: Vec<_> = (0..15)
            .map(|_| {
                let start = std::time::Instant::now();
                std::hint::black_box(run());
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        all.sort_by(f64::total_cmp);
        println!("{name}: median {:.2} ms, max {:.2} ms", all[7], all[14]);
        run()
    }
    let prefs = time("preferences", options::read_prefs);
    let battery = time("battery", power::battery_present);
    let id = time("active", || active_scheme().unwrap());
    time("one plan", || read_plan(id, String::new(), &prefs, battery));
    time("settings", || power::fields(id));
    time("system", system::read);
    time("tweaks", tweaks::States::read);
    let _ = time("rules", || Config::read(&prefs.data));
    let screens = time("screens", read_screens);
    time("all but screens", || {
        Snapshot::capture(None, Some(screens.clone()))
    });
    time("all", || Snapshot::capture(None, None));
}
