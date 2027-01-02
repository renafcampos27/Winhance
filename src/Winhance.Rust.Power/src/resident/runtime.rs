#[path = "cpu_guard.rs"]
mod cpu_guard;
#[path = "flyout.rs"]
pub(crate) mod flyout;
#[path = "tray.rs"]
pub(crate) mod tray;
use crate::automation::{Config, Engine, Inputs, Move};
use crate::{display, history, keys, power, preferences, watch::Watch};
use flyout::Symbol;
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};
fn notify_editor(message: u32) {
    unsafe {
        let h = FindWindowW(w!("WinhanceStage23Shell"), std::ptr::null());
        if !h.is_null() {
            PostMessageW(h, message, 0, 0);
        }
    }
}
use preferences::Preferences;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use winhance_power::overlay::{self, Over};
use winhance_power::{Guid, active_scheme, visit_plans};

// Kept apart from the small display timer IDs and the audit IDs near usize::MAX.
const AUTOMATION_TIMER: usize = 1 << 40;
const PAUSE_TIMER: usize = AUTOMATION_TIMER + 1;
const KEYS_TIMER: usize = AUTOMATION_TIMER + 2;
const BRIGHTNESS_TIMER: usize = AUTOMATION_TIMER + 3;
const PAUSE: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug)]
pub(crate) enum Work {
    Logon,
    /// The plan and what asked for it.
    Select(String, &'static str),
    Refresh(String),
    Audit(String, bool, u64),
    Automate(String, String),
    /// Turns off the power mode of Windows that lies over this plan.
    PlanValues(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WorkStatus {
    Done,
    WaitingForDisplay,
    Corrected,
    /// More presses came in, so the values of this plan were not finished.
    Passed,
}

pub(crate) enum Event {
    /// A function key with an action was pressed.
    Key(usize),
    KeyFailed(String),
    Ready,
    PowerChanged(Option<bool>),
    Brightness,
    CpuChanged,
    Edited,
    BindingsChanged,
    MonitorArrived,
    Retry(usize),
    Completed(Work, Result<WorkStatus, String>),
    Menu,
    Open,
    Close,
    TaskbarCreated,
    WatchFailed,
    Foreground(u32),
    Exited(u32),
    Suspended,
    Resumed,
}

impl Preferences {
    fn slots(&self, pt: bool) -> Vec<tray::Plan> {
        let Some(slots) = self.data["TrayPowerPlanGuids"].as_array() else {
            return Vec::new();
        };
        let mut plans: Vec<_> = slots
            .iter()
            .take(3)
            .enumerate()
            .filter_map(|(slot, entry)| {
                Some(tray::Plan {
                    guid: entry.as_str()?.to_owned(),
                    label: if pt {
                        format!("Plano {} indisponível", slot + 1)
                    } else {
                        format!("Plan {} unavailable", slot + 1)
                    },
                    installed: false,
                    active: false,
                })
            })
            .collect();
        visit_plans(|scheme, name, active| {
            let guid = scheme.to_string();
            if let Some(plan) = plans
                .iter_mut()
                .find(|p| p.guid.eq_ignore_ascii_case(&guid))
            {
                plan.guid = guid;
                plan.label = String::from_utf16_lossy(name);
                if plan.label.is_empty() {
                    plan.label = plan.guid.clone();
                }
                plan.installed = true;
                plan.active = active;
            }
            true
        });
        plans
    }
}

#[derive(Default)]
struct Cycle {
    active: Option<String>,
    pending: bool,
    attempts: u8,
}

impl Cycle {
    fn recover_missing(&mut self, current: Option<String>) -> Option<u32> {
        if self.pending && self.active.is_none() {
            if current.is_some() {
                self.observe(current);
            } else {
                self.attempts += 1;
                if self.attempts >= 3 {
                    self.pending = false;
                } else {
                    return Some(5000);
                }
            }
        }
        None
    }
    fn observe(&mut self, current: Option<String>) -> bool {
        let Some(current) = current else { return false };
        if self.active.as_ref() == Some(&current) {
            return false;
        }
        self.active = Some(current);
        self.attempts = 0;
        self.pending = true;
        true
    }

    fn complete(&mut self, plan: &str, confirmed: bool) -> Option<u32> {
        if self.active.as_deref() != Some(plan) {
            return None;
        }
        if confirmed || self.attempts >= 3 {
            self.pending = false;
            return None;
        }
        Some(if self.attempts == 1 { 5000 } else { 10000 })
    }
}

enum ExitAction {
    Close,
    Open,
}

struct Resident {
    native: bool,
    /// Before the tray, so the keys are free when the next copy may start.
    keys: keys::Keys,
    keys_attempts: u8,
    /// Count deliberate presses until the in-flight selection has finished.
    pending_steps: usize,
    /// A plan picked in the menu while another change was running.
    pending_plan: Option<String>,
    /// The plan the key presses are heading to, until Windows settles it.
    key_goal: Option<String>,
    /// The message already says that the plan of the last press is active.
    key_said: bool,
    /// The plans of this run of presses. Asking Windows again while it changes
    /// the plan can hold this thread, and the message, for almost a second.
    key_list: Vec<(tray::Plan, Symbol)>,
    screen_hold: ScreenHold,
    flyout: flyout::Flyout,
    guard: cpu_guard::Guard,
    ac_line: Option<bool>,
    tray: tray::Tray,
    sender: Sender<Event>,
    executable: PathBuf,
    settings: PathBuf,
    cycle: Cycle,
    logon: bool,
    resume_confirmation: bool,
    ready: bool,
    busy: bool,
    audit: Option<(usize, String, bool)>,
    epoch: u64,
    deferred: bool,
    exit_action: Option<ExitAction>,
    automation: Automation,
}

#[derive(Default)]
struct Automation {
    config: Config,
    config_error: Option<String>,
    engine: Engine,
    watch: Option<Watch>,
    /// Some(None) lasts until the user resumes it.
    paused: Option<Option<SystemTime>>,
    /// An evaluation arrived while another operation was running.
    due: bool,
    /// The last change, with its attempts, until Windows confirms it.
    pending: Option<(Move, u8)>,
    before_sleep: Option<Guid>,
}

/// Whether Windows uses other processor values than those of the active plan.
fn over_plan() -> bool {
    active_scheme().is_ok_and(|plan| {
        power_source()
            .0
            .is_some_and(|ac| overlay::replaces(plan, ac))
    })
}
fn power_source() -> (Option<bool>, Option<u8>) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return (None, None);
    }
    (
        match status.ACLineStatus {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
    )
}

const PLAN_ACTIVE: &str = "Plano de energia ativo";
const PLAN_CHANGING: &str = "A mudar o plano de energia…";
const KEY_SELECTION: &str = "escolhido com uma tecla";
const MENU_SELECTION: &str = "escolhido no ícone";

/// The plan key goes through plans on the way to another. A different screen
/// frequency turns the screen black for a moment, so it waits until the person
/// stays in a plan.
#[derive(Default)]
struct ScreenHold(Option<Instant>);
impl ScreenHold {
    const STAY: Duration = Duration::from_secs(3);
    fn start(&mut self, now: Instant) {
        self.0 = Some(now + Self::STAY);
    }
    /// Milliseconds still to wait, if any.
    fn left(&self, now: Instant) -> Option<u32> {
        let left = self.0?.checked_duration_since(now)?;
        // Rounded up: a timer that comes too early would only wait again.
        (!left.is_zero()).then(|| left.as_millis() as u32 + 1)
    }
}

/// The kind of a plan does not change, so Windows is asked once for each.
fn symbol(plan: &str) -> Symbol {
    static KNOWN: Mutex<Vec<(String, Symbol)>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, symbol)) = known.iter().find(|(id, _)| id.eq_ignore_ascii_case(plan)) {
        return *symbol;
    }
    let kind = plan.parse().ok().and_then(power::personality);
    let symbol = Symbol::of_plan(kind);
    if kind.is_some() {
        known.push((plan.to_owned(), symbol));
    }
    symbol
}

/// Where the next press starts from: the plan earlier presses are still
/// heading to, or the active one.
fn heading<'a>(
    plans: impl IntoIterator<Item = &'a tray::Plan, IntoIter: Clone>,
    goal: Option<&str>,
) -> Option<usize> {
    let plans = plans.into_iter();
    goal.and_then(|goal| {
        plans
            .clone()
            .position(|plan| plan.guid.eq_ignore_ascii_case(goal))
    })
    .or_else(|| plans.clone().position(|plan| plan.active))
}

fn source_changed(previous: &mut Option<bool>, current: Option<bool>) -> bool {
    let Some(next) = current else { return false };
    previous.replace(next).is_some_and(|last| last != next)
}

// Apply only the final selection. Three presses across three plans are a full turn.
fn cycle_target(count: usize, active: Option<usize>, steps: usize) -> Option<usize> {
    if count == 0 || steps == 0 {
        return None;
    }
    let slot = (active.unwrap_or(count - 1) + steps % count) % count;
    (Some(slot) != active).then_some(slot)
}

impl Resident {
    fn current() -> Option<String> {
        active_scheme().ok().map(|plan| plan.to_string())
    }

    /// Reads the rules again and starts or stops the app notifications.
    fn load_rules(&mut self) {
        if !self.native {
            return;
        }
        let prefs = Preferences::read(&self.settings).map_err(|e| e.to_string());
        if let Ok(prefs) = &prefs {
            overlay::keep(prefs.enabled(overlay::FOLLOWS));
        }
        let loaded = prefs.and_then(|prefs| Config::read(&prefs.data));
        let auto = &mut self.automation;
        let config = match loaded {
            Ok(config) => {
                auto.config_error = None;
                config
            }
            Err(error) => {
                if auto.config_error.as_ref() != Some(&error) {
                    self.tray.notify("Winhance · Automação", &error);
                    auto.config_error = Some(error);
                }
                Config::default()
            }
        };
        if !config.enabled {
            if auto.config.enabled {
                history::record("Automação desligada");
            }
            let config_error = auto.config_error.take();
            self.resume_timer(None);
            self.automation = Automation {
                config_error,
                ..Default::default()
            };
            return;
        }
        if config == auto.config {
            return;
        }
        if !auto.config.enabled {
            history::record("Automação ligada");
        }
        auto.config = config;
        auto.engine.rearm();
        if auto.config.apps.is_empty() {
            auto.watch = None;
        } else if auto.watch.is_none() {
            auto.watch = Watch::new(self.tray.window_id());
            if auto.watch.is_none() {
                self.tray.notify(
                    "Winhance · Automação",
                    "O Windows recusou o aviso de abertura de aplicações.",
                );
            }
        }
        self.scan_apps();
        self.evaluate_in(500);
    }

    /// Takes the function keys that the person chose, or gives them back.
    fn load_keys(&mut self) {
        self.keys_attempts = 0;
        self.take_keys();
    }

    /// A key can be busy for a moment, for example while another copy closes.
    fn take_keys(&mut self) {
        if !self.native {
            return;
        }
        let hwnd = self.tray.window_id() as _;
        unsafe { KillTimer(hwnd, KEYS_TIMER) };
        let missing = match Preferences::read(&self.settings) {
            Ok(prefs) => self.keys.apply(keys::Config::read(&prefs.data)),
            Err(error) => vec![format!("({error})")],
        };
        if missing.is_empty() {
            return;
        }
        self.keys_attempts = self.keys_attempts.saturating_add(1);
        let list = missing.join(", ");
        if self.keys_attempts == 4 {
            history::record(&format!("Teclas por ligar: {list}"));
            let text = format!("Outro programa está a usar {list}. O Winhance volta a tentar.");
            self.tray.notify("Winhance · Teclas", &text);
        }
        let delay = if self.keys_attempts < 4 { 1500 } else { 30000 };
        unsafe { SetTimer(hwnd, KEYS_TIMER, delay, None) };
    }

    fn key(&mut self, index: usize) {
        keys::remember(self.tray.window_id(), index);
        // Nothing was saved or changed, so the window does not read everything again.
        notify_editor(WM_APP + 19);
        match self.keys.action(index) {
            None | Some(keys::Action::Nothing) => {}
            Some(keys::Action::WindowsKey) => match self.keys.toggle_windows_key() {
                Ok(true) => self.flyout.say(
                    Symbol::Locked,
                    "Tecla Windows bloqueada",
                    "Prima a mesma tecla para a desbloquear.",
                    false,
                ),
                Ok(false) => self.flyout.say(
                    Symbol::Unlocked,
                    "Tecla Windows desbloqueada",
                    "Volta a funcionar como sempre.",
                    false,
                ),
                Err(error) => self.tray.notify("Winhance · Teclas", &error),
            },
            Some(keys::Action::NextPlan) => self.plan_key(),
            Some(action) => {
                let sender = self.sender.clone();
                let hwnd = self.tray.window_id();
                std::thread::spawn(move || {
                    if let Err(error) = keys::perform(&action) {
                        tray::post(&sender, hwnd, Event::KeyFailed(error));
                    }
                });
            }
        }
    }

    /// The plans of the icon menu that a key goes through.
    fn key_plans(&self) -> Vec<tray::Plan> {
        let prefs = Preferences::read(&self.settings).unwrap_or_default();
        let mut plans = prefs.slots(true);
        plans.retain(|plan| plan.installed);
        plans
    }

    /// Names the plan with the press. The change itself takes longer, and
    /// several presses in a row are answered one by one.
    fn plan_key(&mut self) {
        self.screen_hold.start(Instant::now());
        self.key_said = false;
        if self.key_goal.is_none() || self.key_list.is_empty() {
            self.list_plans();
        }
        let plans = &self.key_list;
        let from = heading(plans.iter().map(|(plan, _)| plan), self.key_goal.as_deref());
        if let Some(next) = cycle_target(plans.len(), from, 1) {
            let (plan, symbol) = &plans[next];
            self.flyout.say(*symbol, &plan.label, PLAN_CHANGING, true);
            self.key_goal = Some(plan.guid.clone());
        }
        self.next_plan(1);
    }

    /// Windows has changed the plan. Checking every value takes longer, so the
    /// message does not wait for it. A failed check replaces it.
    fn confirm_key(&mut self) {
        if self.key_said || self.waiting() {
            return;
        }
        let goal = self.key_goal.as_deref();
        let chosen = |plan: &&(tray::Plan, Symbol)| {
            goal.is_some_and(|goal| plan.0.guid.eq_ignore_ascii_case(goal))
        };
        if let Some((plan, symbol)) = self.key_list.iter().find(chosen)
            && Self::current().is_some_and(|now| now.eq_ignore_ascii_case(&plan.guid))
        {
            self.key_said = true;
            self.flyout.say(*symbol, &plan.label, PLAN_ACTIVE, false);
        }
    }

    /// Replaces the waiting message with the plan Windows reports.
    fn settle_key(&mut self, failed: bool) {
        self.confirm_key();
        if self.key_goal.take().is_none() || (self.key_said && !failed) {
            return;
        }
        let Some(plan) = active_scheme().ok() else {
            return self.flyout.hide();
        };
        let symbol = symbol(&plan.to_string());
        let state = if failed {
            "Não foi possível mudar de plano"
        } else {
            PLAN_ACTIVE
        };
        self.flyout
            .say(symbol, &history::plan_name(plan), state, false);
    }

    /// True when the running change of plan is not the last one.
    fn waiting(&self) -> bool {
        self.pending_steps > 0 || self.pending_plan.is_some()
    }

    /// The plans with their symbols, for the messages.
    fn list_plans(&mut self) {
        let plans = self.key_plans().into_iter();
        self.key_list = plans
            .map(|p| (symbol(&p.guid), p))
            .map(|(s, p)| (p, s))
            .collect();
    }

    /// A plan of the icon menu. It is final, so it replaces what still waits.
    fn pick_plan(&mut self, guid: String) {
        let plan = guid.parse().map_or(guid.clone(), history::plan_name);
        self.flyout.say(symbol(&guid), &plan, PLAN_CHANGING, true);
        self.list_plans();
        self.key_goal = Some(guid.clone());
        self.key_said = self.busy;
        if !self.busy {
            return self.start_operation(Work::Select(guid, MENU_SELECTION));
        }
        self.pending_steps = 0;
        self.pending_plan = Some(guid);
        // A change that is running does not have to finish its plan.
        power::MOVE_ON.store(true, Relaxed);
    }

    /// Goes through the plans of the icon menu.
    fn next_plan(&mut self, steps: usize) {
        if self.busy {
            self.pending_steps = self.pending_steps.saturating_add(steps);
            // A change that is running does not have to finish its plan.
            power::MOVE_ON.store(true, Relaxed);
            return;
        }
        let plans = self.key_plans();
        let now = plans.iter().position(|plan| plan.active);
        if let Some(next) = cycle_target(plans.len(), now, steps) {
            self.start_operation(Work::Select(plans[next].guid.clone(), KEY_SELECTION));
        } else if plans.len() < 2 {
            let text = "Não há outro plano nos atalhos do ícone. Escolha-os nas Definições.";
            self.tray.notify("Winhance · Teclas", text);
        }
    }

    fn scan_apps(&mut self) {
        if let Some(watch) = &mut self.automation.watch
            && let Err(error) = watch.scan(&self.automation.config)
        {
            history::record(&error);
        }
    }

    /// Several events for one change end up in a single evaluation.
    fn evaluate_in(&self, delay: u32) {
        if self.automation.config.enabled && self.automation.paused.is_none() {
            unsafe { SetTimer(self.tray.window_id() as _, AUTOMATION_TIMER, delay, None) };
        }
    }

    fn evaluate(&mut self) {
        let auto = &mut self.automation;
        if !auto.config.enabled || auto.paused.is_some() || self.exit_action.is_some() {
            return;
        }
        if self.busy {
            auto.due = true;
            return;
        }
        auto.due = false;
        let Ok(active) = active_scheme() else {
            return self.evaluate_in(5000);
        };
        let (ac, percent) = power_source();
        let running = auto.watch.as_ref().map(Watch::paths).unwrap_or_default();
        let inputs = Inputs {
            ac,
            percent,
            running: &running,
        };
        if let Some(next) = auto.engine.step(&auto.config, &inputs, active) {
            auto.pending = Some((next, 0));
        }
        let Some((next, attempts)) = &mut auto.pending else {
            return;
        };
        *attempts += 1;
        let work = Work::Automate(next.plan.to_string(), next.cause.clone());
        self.start_operation(work);
    }

    fn automated(&mut self, plan: &str, result: &Result<WorkStatus, String>) {
        let Err(error) = result else {
            self.automation.pending = None;
            return;
        };
        let reached = Self::current().as_deref() == Some(plan);
        let retry = !reached
            && self
                .automation
                .pending
                .as_ref()
                .is_some_and(|(_, attempts)| *attempts < 3);
        if retry {
            self.evaluate_in(3000);
        } else {
            self.automation.pending = None;
            history::record(&format!("Falha na mudança automática: {error}"));
            self.tray.notify("Winhance · Automação", error);
        }
    }

    fn resume_timer(&self, delay: Option<Duration>) {
        let hwnd = self.tray.window_id() as _;
        unsafe {
            match delay {
                Some(delay) => SetTimer(hwnd, PAUSE_TIMER, delay.as_millis() as u32, None) as i32,
                None => KillTimer(hwnd, PAUSE_TIMER),
            }
        };
    }

    fn pause(&mut self, duration: Option<Duration>) {
        self.automation.paused = Some(duration.map(|d| SystemTime::now() + d));
        self.automation.pending = None;
        self.resume_timer(duration);
        history::record(if duration.is_some() {
            "Automação em pausa durante 1 hora"
        } else {
            "Automação em pausa até ser retomada"
        });
    }

    fn unpause(&mut self) {
        if self.automation.paused.take().is_some() {
            self.resume_timer(None);
            history::record("Automação retomada");
            self.scan_apps();
            self.evaluate_in(100);
        }
    }

    fn resumed(&mut self) {
        let before = self.automation.before_sleep.take();
        let current = active_scheme().ok();
        match (before, current) {
            (_, None) => history::record("Retoma da suspensão: plano ativo indisponível"),
            (Some(before), Some(now)) if before != now => history::record(&format!(
                "Retoma da suspensão: o plano mudou de {} para {}",
                history::plan_name(before),
                history::plan_name(now)
            )),
            (_, Some(now)) => history::record(&format!(
                "Retoma da suspensão: {} ativo, a verificar CPU e ecrã",
                history::plan_name(now)
            )),
        }
        self.schedule_cpu(Self::current(), false, 8000);
        if !self.busy {
            self.cycle = Cycle {
                active: Self::current(),
                pending: true,
                attempts: 0,
            };
            self.tray.schedule(5000);
        }
        // Timers stop during sleep, so check the clock as well.
        if let Some(Some(until)) = self.automation.paused {
            match until.duration_since(SystemTime::now()) {
                Ok(left) => self.resume_timer(Some(left.min(PAUSE))),
                Err(_) => self.unpause(),
            }
        }
        self.scan_apps();
        self.evaluate_in(3000);
    }

    fn update_tip(&mut self) {
        let Ok(active) = active_scheme() else { return };
        let auto = &self.automation;
        let suffix = if auto.paused.is_some() {
            " · Automação em pausa".to_owned()
        } else {
            auto.engine
                .reason(active)
                .map(|reason| format!(" · {}", reason.label()))
                .unwrap_or_default()
        };
        self.tray
            .set_tip(format!("Winhance · {}{suffix}", history::plan_name(active)));
    }

    fn start_operation(&mut self, work: Work) {
        self.busy = true;
        power::MOVE_ON.store(false, Relaxed);
        let path = self.settings.clone();
        let sender = self.sender.clone();
        let hwnd = self.tray.window_id();
        let minima_only = self.guard.minima_only;
        std::thread::spawn(move || {
            let result = match &work {
                Work::Audit(plan, verify, _) => {
                    power::audit_scoped(&path, plan, *verify, minima_only).map(|fixed| {
                        if fixed {
                            WorkStatus::Corrected
                        } else {
                            WorkStatus::Done
                        }
                    })
                }
                Work::Automate(plan, cause) => {
                    power::automate(&path, plan, cause).map(|()| WorkStatus::Done)
                }
                Work::Logon => power::logon(&path).map(|()| WorkStatus::Done),
                Work::PlanValues(plan) => overlay::choose(overlay::NONE).and_then(|()| {
                    // Windows writes its own processor values in the plan right after.
                    std::thread::sleep(Duration::from_millis(400));
                    power::audit_scoped(&path, plan, false, minima_only)?;
                    if over_plan() {
                        return Err("O Windows continua a passar por cima do plano.".into());
                    }
                    Ok(WorkStatus::Done)
                }),
                Work::Select(guid, cause) => power::select(&path, guid, cause).map(|finished| {
                    if finished {
                        WorkStatus::Done
                    } else {
                        WorkStatus::Passed
                    }
                }),
                Work::Refresh(guid) => display::apply_saved(&path, guid),
            };
            tray::post(&sender, hwnd, Event::Completed(work, result));
        });
    }

    fn schedule_cpu(&mut self, plan: Option<String>, verify: bool, delay: u32) {
        self.schedule_scoped(plan, verify, delay, false)
    }

    fn schedule_scoped(
        &mut self,
        plan: Option<String>,
        verify: bool,
        delay: u32,
        minima_only: bool,
    ) {
        if !self.native {
            return;
        }
        let hwnd = self.tray.window_id() as _;
        self.guard.minima_only = minima_only;
        if let Some((timer, _, _)) = self.audit.take() {
            unsafe {
                KillTimer(hwnd, timer);
            }
        }
        self.epoch = self.epoch.wrapping_add(1);
        if let Some(guid) = plan {
            let id = unsafe {
                SetTimer(
                    hwnd,
                    usize::MAX - (self.epoch as usize & 0x7fff),
                    delay,
                    None,
                )
            };
            if id != 0 {
                self.audit = Some((id, guid, verify))
            } else {
                history::record("Não foi possível agendar a verificação da CPU.");
            }
        }
    }
    fn refresh(&mut self) {
        if !self.cycle.pending || self.busy || self.exit_action.is_some() {
            return;
        }
        if self.cycle.active.is_none()
            && let Some(delay) = self.cycle.recover_missing(Self::current())
        {
            self.tray.schedule(delay);
            return;
        }
        let Some(plan) = self.cycle.active.clone() else {
            return;
        };
        if !display::has_saved(&self.settings, &plan) {
            self.cycle.pending = false;
            return;
        }
        if let Some(left) = self.screen_hold.left(Instant::now()) {
            self.tray.schedule(left);
            return;
        }
        self.cycle.attempts += 1;
        self.start_operation(Work::Refresh(plan));
    }

    fn handle(&mut self, event: Event) -> bool {
        let update_tip = self.native
            && !matches!(
                event,
                Event::Foreground(_)
                    | Event::CpuChanged
                    | Event::Brightness
                    | Event::Retry(BRIGHTNESS_TIMER)
            );
        let startup = matches!(event, Event::Ready) && !self.logon;
        let reset = matches!(
            event,
            Event::Ready
                | Event::Edited
                | Event::BindingsChanged
                | Event::Resumed
                | Event::Completed(Work::Select(..) | Work::Logon | Work::Automate(..), _)
        ) || matches!(event,Event::PowerChanged(Some(ac)) if self.ac_line.is_some_and(|last|last!=ac));
        let follow = matches!(
            event,
            Event::PowerChanged(_) | Event::Completed(Work::Refresh(_), _)
        );
        let keep = self.process(event);
        if keep && self.native && self.ready {
            if reset || follow {
                let plan = if reset {
                    Self::current()
                } else {
                    self.cycle.active.clone()
                };
                self.guard.sync(&self.settings, plan, reset);
                if startup {
                    self.guard.dirty = true;
                }
            }
            self.consume_cpu_change();
        }
        // During a run of presses the last change brings the text of the icon.
        if keep && update_tip && self.key_goal.is_none() {
            self.update_tip();
        }
        keep
    }

    /// Coalesce bursts. Existing audits will read the same keys. During writes hold
    /// the event until completion, when the audit's outcome and next step are known.
    fn consume_cpu_change(&mut self) {
        if self.busy || !std::mem::take(&mut self.guard.dirty) || self.exit_action.is_some() {
            return;
        }
        let Some(plan) = self.guard.plan().map(str::to_owned) else {
            return;
        };
        if self.audit.as_ref().is_some_and(|(_, id, _)| id == &plan) {
            return;
        }
        if Self::current().as_ref() != Some(&plan) {
            return;
        }
        // At the limit run a read-only comparison. An echo of our own write is harmless.
        let verify = self.guard.at_limit(std::time::Instant::now());
        self.schedule_scoped(Some(plan), verify, 900, true);
    }

    fn process(&mut self, event: Event) -> bool {
        match event {
            Event::Ready => {
                self.ready = true;
                overlay::follow();
                self.cycle.active = Self::current();
                if self.logon {
                    self.start_operation(Work::Logon);
                } else if self.resume_confirmation {
                    self.cycle.pending = true;
                    self.tray.schedule(5000);
                }
                self.load_rules();
                self.load_keys();
            }
            Event::Key(index) if self.ready && self.exit_action.is_none() => self.key(index),
            Event::KeyFailed(error) => self.tray.notify("Winhance · Teclas", &error),
            Event::Foreground(pid) => {
                if let Some(watch) = &mut self.automation.watch {
                    match watch.inspect(&self.automation.config, pid) {
                        Ok(true) => self.evaluate_in(500),
                        Ok(false) => {}
                        Err(error) => history::record(&error),
                    }
                }
            }
            Event::Exited(pid) => {
                if self
                    .automation
                    .watch
                    .as_mut()
                    .is_some_and(|watch| watch.remove(pid))
                {
                    // Launchers often restart the game. Look again before restoring.
                    self.scan_apps();
                    self.evaluate_in(3000);
                }
            }
            Event::Suspended => self.automation.before_sleep = active_scheme().ok(),
            Event::Resumed if self.ready && self.native => self.resumed(),
            // Moving the slider of Windows reports many levels. The last one counts.
            Event::Brightness => unsafe {
                SetTimer(self.tray.window_id() as _, BRIGHTNESS_TIMER, 300, None);
            },
            Event::Retry(BRIGHTNESS_TIMER) => {
                // During a change of plan it is not clear yet whose level this is.
                if !self.busy {
                    unsafe { KillTimer(self.tray.window_id() as _, BRIGHTNESS_TIMER) };
                    power::same_brightness();
                }
            }
            Event::Retry(AUTOMATION_TIMER) => {
                unsafe { KillTimer(self.tray.window_id() as _, AUTOMATION_TIMER) };
                self.scan_apps();
                self.evaluate();
            }
            Event::Retry(PAUSE_TIMER) => self.unpause(),
            Event::Retry(KEYS_TIMER) => self.take_keys(),
            Event::WatchFailed => return false,
            Event::MonitorArrived if self.ready && !self.cycle.pending => {
                // Allow a newly attached panel to finish initialising. Frequency
                // changes alone never rearm a confirmed cycle.
                self.cycle.active = Self::current();
                self.cycle.attempts = 0;
                self.cycle.pending = self.cycle.active.is_some();
                if self.cycle.pending {
                    self.tray.schedule(1500);
                }
            }
            Event::CpuChanged if self.ready && self.native => self.guard.dirty = true,
            Event::PowerChanged(ac) if self.ready => {
                overlay::look_again();
                self.confirm_key();
                self.evaluate_in(1500);
                let changed = source_changed(&mut self.ac_line, ac);
                let plan_changed = self.cycle.observe(Self::current());
                if plan_changed || changed {
                    // Let the vendor driver finish its work. A newer event replaces
                    // this check. Retry and audit both re-check the active GUID.
                    self.schedule_cpu(self.cycle.active.clone(), false, 6000);
                }
                if plan_changed {
                    self.tray.cancel_timer();
                    self.refresh();
                }
            }
            Event::BindingsChanged if self.ready => {
                self.load_rules();
                self.load_keys();
            }
            Event::Edited if self.ready => {
                self.schedule_cpu(Self::current(), false, 6000);
                self.load_rules();
                self.load_keys();
            }
            Event::Retry(id) if self.audit.as_ref().is_some_and(|t| t.0 == id) => {
                let (_, plan, verify) = self.audit.take().unwrap();
                unsafe {
                    KillTimer(self.tray.window_id() as _, id);
                }
                if self.busy {
                    self.schedule_scoped(Some(plan), verify, 1500, self.guard.minima_only)
                } else if Self::current().as_ref() == Some(&plan) {
                    self.start_operation(Work::Audit(plan, verify, self.epoch))
                }
            }
            Event::Retry(id) if self.tray.consume_timer(id) => {
                if self.busy {
                    self.deferred = true;
                } else {
                    self.refresh()
                }
            }
            Event::Completed(work, result) => {
                let passed = result == Ok(WorkStatus::Passed);
                if self.native {
                    match &work {
                        // The window waits for the plan that the presses end on.
                        Work::Select(..) if passed => {}
                        Work::Select(..) | Work::Logon | Work::Automate(..) => {
                            notify_editor(WM_APP + 15)
                        }
                        Work::Refresh(_) if result == Ok(WorkStatus::Done) => {
                            notify_editor(WM_APP + 14)
                        }
                        _ => {}
                    }
                }
                self.busy = false;
                let deferred = std::mem::take(&mut self.deferred);
                match work {
                    Work::Audit(plan, verify, epoch) => {
                        if self.epoch == epoch && Self::current().as_ref() == Some(&plan) {
                            if result.as_ref().is_err_and(|e| e == power::BUSY) {
                                // Nothing is wrong with the values. The window is still at work.
                                self.schedule_scoped(
                                    Some(plan),
                                    verify,
                                    5000,
                                    self.guard.minima_only,
                                );
                            } else if let Err(e) = result {
                                let mut message = e;
                                if self.guard.plan() == Some(plan.as_str()) {
                                    self.guard.pause();
                                    message.push_str(" Proteção em pausa. Use \"Repor no Windows\" ou mude de plano para retomar.");
                                }
                                history::record(&format!(
                                    "Verificação do processador em {} · {message}",
                                    plan.parse().map_or(plan.clone(), history::plan_name)
                                ));
                                self.tray.notify("Winhance · CPU", &message);
                                notify_editor(WM_APP + 17);
                            } else if !verify && result == Ok(WorkStatus::Corrected) {
                                notify_editor(WM_APP + 17);
                                if self.guard.plan() == Some(plan.as_str()) {
                                    self.guard.corrected(std::time::Instant::now());
                                }
                                self.schedule_scoped(
                                    Some(plan),
                                    true,
                                    4000,
                                    self.guard.minima_only,
                                );
                            }
                        }
                        if self.cycle.pending && (deferred || self.cycle.attempts == 0) {
                            self.refresh();
                        }
                    }
                    Work::Logon => {
                        self.schedule_cpu(Self::current(), false, 12000);
                        if let Err(error) = &result {
                            self.tray.notify("Winhance · Energia", error);
                        }
                        self.cycle = Cycle {
                            active: Self::current(),
                            pending: true,
                            attempts: 0,
                        };
                        self.tray.schedule(5000);
                    }
                    Work::PlanValues(plan) => {
                        match &result {
                            Ok(_) => {
                                let name = plan.parse().map_or(plan.clone(), history::plan_name);
                                let text = "A usar os valores do plano";
                                self.flyout.say(symbol(&plan), &name, text, false);
                                overlay::look_again();
                                history::record(&format!(
                                    "{name}: o modo de energia do Windows deixou de anular o plano"
                                ));
                            }
                            Err(error) => {
                                history::record(&format!("Falha no modo de energia · {error}"));
                                self.tray.notify("Winhance · Energia", error);
                            }
                        }
                        self.schedule_cpu(Self::current(), false, 3000);
                        notify_editor(WM_APP + 17);
                    }
                    Work::Automate(plan, _) => {
                        self.schedule_cpu(Self::current(), false, 6000);
                        self.automated(&plan, &result);
                        self.cycle.observe(Self::current());
                        self.refresh();
                    }
                    Work::Select(plan, cause) => {
                        // The user decided. Drop an automatic change still waiting.
                        self.automation.pending = None;
                        // A plan picked in the menu is final. A key may go on.
                        if cause == KEY_SELECTION {
                            self.screen_hold.start(Instant::now());
                        } else if !self.waiting() {
                            self.screen_hold = ScreenHold::default();
                        }
                        let current = Self::current();
                        if let Err(error) = &result {
                            let name = plan.parse().map_or(plan.clone(), history::plan_name);
                            history::record(&format!("Falha na seleção do plano {name} · {error}"));
                            self.tray.notify("Winhance · Energia", error);
                        } else if current.as_deref() == Some(&plan) {
                            self.schedule_cpu(current.clone(), false, 6000);
                        }
                        // The message is also open for a plan that waited in the menu.
                        if self.key_goal.is_some() && !self.waiting() {
                            self.settle_key(result.is_err());
                        }
                        self.cycle.observe(current);
                        // Waiting presses go on to another plan. The screen follows
                        // the last one only: each adjustment can take seconds.
                        if !self.waiting() {
                            self.refresh();
                        }
                    }
                    Work::Refresh(plan) => {
                        if self.cycle.observe(Self::current()) {
                            self.refresh();
                        } else if let Some(delay) =
                            self.cycle.complete(&plan, result == Ok(WorkStatus::Done))
                        {
                            self.tray.schedule(delay);
                        } else if self.cycle.active.as_deref() != Some(&plan) {
                            self.refresh();
                        } else if let Err(error) = &result {
                            // WaitingForDisplay expires quietly. A monitor arrival
                            // can start a new cycle without a periodic timer.
                            self.tray.notify("Winhance · Frequência do ecrã", error);
                        }
                    }
                }
                if !self.busy
                    && self.exit_action.is_none()
                    && let Some(plan) = self.pending_plan.take()
                {
                    // Also when Windows is on it already: it may only have been passed.
                    self.key_said = false;
                    self.start_operation(Work::Select(plan, MENU_SELECTION));
                    if self.pending_steps > 0 {
                        power::MOVE_ON.store(true, Relaxed);
                    }
                }
                if !self.busy && self.exit_action.is_none() && self.pending_steps > 0 {
                    let steps = std::mem::take(&mut self.pending_steps);
                    self.next_plan(steps);
                    // A full turn ends on the plan already active and starts nothing.
                    if !self.busy {
                        let unfinished = Self::current().filter(|_| passed);
                        if let Some(plan) = unfinished {
                            // Its values were left out, because it seemed to be on the way.
                            self.start_operation(Work::Select(plan, KEY_SELECTION));
                            self.confirm_key();
                        } else {
                            self.settle_key(false);
                            self.refresh();
                        }
                    }
                }
                if self.automation.due && !self.busy {
                    self.evaluate();
                }
            }
            Event::Menu if self.ready && self.exit_action.is_none() => {
                let prefs = Preferences::read(&self.settings).unwrap_or_default();
                let pt = prefs.portuguese();
                let mut plans = prefs.slots(pt);
                if self.native {
                    plans.retain(|p| p.installed);
                }
                let automation = match (&self.automation.config, &self.automation.paused) {
                    (config, _) if !config.enabled => tray::Automation::Off,
                    (_, None) => tray::Automation::Running,
                    _ => tray::Automation::Paused,
                };
                // Said only while nothing else is changing the plan.
                let over = match overlay::over() {
                    _ if self.busy || !self.native => Over::Nothing,
                    // That is put right by itself.
                    Over::Mode if overlay::kept() => Over::Nothing,
                    over => over,
                };
                // For the next time, should Windows have changed something in silence.
                overlay::look_again();
                match self.tray.show_menu(&plans, pt, automation, over) {
                    tray::Selection::PauseHour => self.pause(Some(PAUSE)),
                    tray::Selection::Pause => self.pause(None),
                    tray::Selection::Resume => self.unpause(),
                    tray::Selection::Open => self.exit_action = Some(ExitAction::Open),
                    tray::Selection::Close => self.exit_action = Some(ExitAction::Close),
                    tray::Selection::Plan(guid) => self.pick_plan(guid),
                    tray::Selection::WindowsPower => {
                        if Command::new("explorer.exe")
                            .arg("ms-settings:batterysaver")
                            .spawn()
                            .is_err()
                        {
                            let text = "Não foi possível abrir as definições do Windows.";
                            self.tray.notify("Winhance · Energia", text);
                        }
                    }
                    tray::Selection::PlanValues => {
                        if let Some(plan) = Self::current().filter(|_| !self.busy) {
                            self.start_operation(Work::PlanValues(plan));
                        }
                    }
                    tray::Selection::None => {}
                }
            }
            Event::Open if self.exit_action.is_none() => {
                self.exit_action = Some(ExitAction::Open);
            }
            Event::Close => self.exit_action = Some(ExitAction::Close),
            Event::TaskbarCreated => {
                let _ = self.tray.add_icon();
            }
            _ => {}
        }
        if !self.busy
            && (self.ready || matches!(self.exit_action, Some(ExitAction::Close)))
            && let Some(action) = self.exit_action.take()
        {
            if matches!(action, ExitAction::Open) {
                let mut app = Command::new(&self.executable);
                if self.native {
                    if app.arg("--from-native").spawn().is_err() {
                        self.tray.notify("Winhance", "Falha ao abrir o editor.");
                    }
                    return true;
                }
                app.arg("--from-resident");
                if self.cycle.pending {
                    app.arg("--resume-display");
                }
                if app.spawn().is_err() {
                    self.tray
                        .notify("Winhance", "Não foi possível abrir o Winhance.");
                    return true;
                }
            }
            if self.native {
                notify_editor(WM_CLOSE);
            }
            return false;
        }
        true
    }
}

pub(crate) fn run(native: bool) -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (logon, parent, resume_confirmation) = match args.as_slice() {
        [arg] if native && arg == "--native-tray" => (false, None, false),
        [arg] if native && arg == "--native-logon" => (true, None, false),
        [arg] if arg == "--logon" => (true, None, false),
        [arg] if arg == "--background" => (false, None, true),
        [arg, pid, pending] if arg == "--handover" && matches!(pending.as_str(), "0" | "1") => {
            let pid = pid.parse::<u32>().map_err(io::Error::other)?;
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            (false, Some(tray::Handle(handle)), pending == "1")
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid resident arguments",
            ));
        }
    };
    let dir = std::env::current_exe()?
        .parent()
        .ok_or_else(|| io::Error::other("Missing directory"))?
        .to_owned();
    let executable = if native {
        std::env::current_exe()?
    } else {
        dir.join("Winhance.exe")
    };
    if !executable.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Missing Winhance.exe",
        ));
    }
    let local = tray::local_app_data()?;
    let settings = local
        .join("Winhance")
        .join("Config")
        .join("UserPreferences.json");
    let (sender, receiver) = std::sync::mpsc::channel();
    let tray = tray::Tray::new(&executable, sender.clone())?;
    let hwnd = tray.window_id();
    let mut resident = Resident {
        native,
        tray,
        sender: sender.clone(),
        executable,
        settings,
        logon,
        resume_confirmation,
        keys: keys::Keys::new(hwnd),
        keys_attempts: 0,
        pending_steps: 0,
        pending_plan: None,
        key_goal: None,
        key_said: false,
        key_list: Vec::new(),
        screen_hold: ScreenHold::default(),
        flyout: flyout::Flyout::new(),
        guard: cpu_guard::Guard::default(),
        ac_line: power_source().0,
        cycle: Cycle::default(),
        ready: false,
        busy: false,
        audit: None,
        epoch: 0,
        deferred: false,
        exit_action: None,
        automation: Automation::default(),
    };
    // The launcher only releases the WinUI process once the native tray is ready.
    if !native {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "READY")?;
        stdout.flush()?;
        drop(stdout);
        let mut go = String::new();
        io::stdin().read_line(&mut go)?;
        if go.trim_end() != "GO" {
            return Ok(());
        }
    }
    if let Some(parent) = parent {
        let handle = parent.0 as usize;
        std::mem::forget(parent); // The waiting thread owns the handle from here.
        std::thread::spawn(move || {
            let result = unsafe { WaitForSingleObject(handle as _, INFINITE) };
            unsafe { CloseHandle(handle as _) };
            tray::post(
                &sender,
                hwnd,
                if result == WAIT_OBJECT_0 {
                    Event::Ready
                } else {
                    Event::WatchFailed
                },
            );
        });
    } else {
        tray::post(&sender, hwnd, Event::Ready);
    }
    tray::pump(receiver, &mut resident)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dispatches real window messages until the condition holds.
    fn pump_until(
        resident: &mut Resident,
        events: &std::sync::mpsc::Receiver<Event>,
        done: impl Fn(&Resident) -> bool,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            while let Ok(event) = events.try_recv() {
                assert!(resident.handle(event));
            }
            if done(resident) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// Uses real process notifications. The rule points at the plan already
    /// active, so there is nothing to change in Windows.
    #[test]
    fn open_app_is_followed_paused_and_released_without_changing_the_plan() {
        let before = active_scheme().unwrap();
        let dir = std::env::temp_dir().join(format!("winhance-auto-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let game = dir.join("JogoTeste.exe");
        let system = std::env::var("SystemRoot").unwrap();
        std::fs::copy(format!(r"{system}\System32\PING.EXE"), &game).unwrap();
        let settings = dir.join("UserPreferences.json");
        let config = |enabled: bool| {
            let data = serde_json::json!({ crate::automation::KEY: {
                "Enabled": enabled,
                "Apps": [{"Path": game.to_str().unwrap(), "Plan": before.to_string()}],
            }});
            std::fs::write(&settings, data.to_string()).unwrap();
        };
        config(true);
        let (sender, events) = std::sync::mpsc::channel();
        let executable = std::env::current_exe().unwrap();
        let tray = match tray::Tray::new(&executable, sender.clone()) {
            Ok(tray) => tray,
            // Never compete with a Winhance icon that is already running.
            Err(error) => {
                eprintln!("skipped: {error}");
                std::fs::remove_dir_all(dir).unwrap();
                return;
            }
        };
        let mut resident = Resident {
            native: true,
            tray,
            sender,
            executable,
            settings: settings.clone(),
            cycle: Cycle::default(),
            logon: false,
            resume_confirmation: false,
            ready: false,
            busy: false,
            audit: None,
            epoch: 0,
            deferred: false,
            exit_action: None,
            keys: keys::Keys::new(0),
            keys_attempts: 0,
            pending_steps: 0,
            pending_plan: None,
            key_goal: None,
            key_said: false,
            key_list: Vec::new(),
            screen_hold: ScreenHold::default(),
            flyout: flyout::Flyout::new(),
            guard: cpu_guard::Guard::default(),
            ac_line: power_source().0,
            automation: Automation::default(),
        };
        let open = || {
            Command::new(&game)
                .args(["-n", "60", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let following = |r: &Resident| r.tray.tip().ends_with("JogoTeste.exe");
        let mut child = open();
        assert!(resident.handle(Event::Ready));
        assert!(pump_until(&mut resident, &events, following));

        resident.pause(None);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(pump_until(&mut resident, &events, |r| {
            r.tray.tip().ends_with("em pausa")
                && r.automation.watch.as_ref().unwrap().paths().is_empty()
        }));
        // Nothing is decided while paused, only after resuming.
        assert!(resident.automation.engine.reason(before).is_some());
        resident.unpause();
        assert!(pump_until(&mut resident, &events, |r| {
            r.automation.engine.reason(before).is_none() && !r.tray.tip().contains("pausa")
        }));

        let mut child = open();
        let pid = child.id();
        assert!(resident.handle(Event::Foreground(pid)));
        assert!(pump_until(&mut resident, &events, following));
        assert!(resident.handle(Event::Suspended));
        assert!(resident.handle(Event::Resumed));
        config(false);
        assert!(resident.handle(Event::Edited));
        assert!(resident.automation.watch.is_none());
        assert!(!resident.tray.tip().contains("JogoTeste"));
        child.kill().unwrap();
        child.wait().unwrap();

        assert!(resident.automation.pending.is_none() && !resident.busy);
        assert_eq!(active_scheme(), Ok(before));
        drop(resident);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_waits_for_plan_but_stops_after_three_missing_reads() {
        let mut c = Cycle {
            pending: true,
            ..Default::default()
        };
        assert_eq!(c.recover_missing(None), Some(5000));
        assert_eq!(c.recover_missing(Some("A".into())), None);
        assert_eq!(c.active.as_deref(), Some("A"));
        assert_eq!(c.attempts, 0);
        let mut c = Cycle {
            pending: true,
            ..Default::default()
        };
        for _ in 0..3 {
            c.recover_missing(None);
        }
        assert!(!c.pending);
    }

    #[test]
    fn confirmation_stops_after_a_match_and_ignores_duplicate_plan_notifications() {
        let mut cycle = Cycle::default();
        assert!(cycle.observe(Some("A".into())));
        cycle.attempts = 1;
        assert_eq!(cycle.complete("A", true), None);
        assert!(!cycle.pending);
        assert!(!cycle.observe(Some("A".into())));
        assert!(!cycle.pending);
    }

    #[test]
    fn stale_confirmation_cannot_end_a_new_plan_and_retries_are_bounded() {
        let mut cycle = Cycle::default();
        assert!(cycle.observe(Some("A".into())));
        assert!(cycle.observe(Some("B".into())));
        assert_eq!(cycle.complete("A", true), None);
        assert!(cycle.pending);
        cycle.attempts = 1;
        assert_eq!(cycle.complete("B", false), Some(5000));
        cycle.attempts = 2;
        assert_eq!(cycle.complete("B", false), Some(10000));
        cycle.attempts = 3;
        assert_eq!(cycle.complete("B", false), None);
        assert!(!cycle.pending);
    }
}

#[test]
fn charger_notifications_ignore_duplicates_percentage_and_unknown_reads() {
    let mut line = None;
    assert!(!source_changed(&mut line, Some(true)));
    assert!(!source_changed(&mut line, Some(true)));
    assert!(!source_changed(&mut line, None));
    assert!(source_changed(&mut line, Some(false)));
    assert!(!source_changed(&mut line, Some(false)));
    assert!(source_changed(&mut line, Some(true)));
}

#[test]
fn cycle_bursts_match_sequential_presses() {
    assert_eq!(cycle_target(0, None, 1), None);
    for count in 1..=3 {
        for active in (0..count).map(Some).chain([None]) {
            for steps in 0..=50 {
                let mut want = active;
                for _ in 0..steps {
                    want = Some(want.map_or(0, |i| (i + 1) % count));
                }
                assert_eq!(cycle_target(count, active, steps).or(active), want);
            }
        }
    }
}

/// The message names a plan with each press, before any change is confirmed.
/// It must name the plan that the presses, applied as they are, end on.
#[test]
fn the_plan_named_with_each_press_is_the_plan_the_presses_end_on() {
    for count in 2..=5 {
        for start in 0..count {
            for presses in 1..=12 {
                let mut plans: Vec<tray::Plan> = (0..count)
                    .map(|i| tray::Plan {
                        guid: format!("PLAN-{i}"),
                        label: String::new(),
                        active: i == start,
                        installed: true,
                    })
                    .collect();
                // The first press starts a change. The others arrive while it runs.
                let first = cycle_target(count, Some(start), 1).unwrap();
                let mut goal: Option<String> = None;
                for _ in 0..presses {
                    let from = heading(&plans, goal.as_deref());
                    let next = cycle_target(count, from, 1).unwrap();
                    // Lower case, as Windows reports a plan.
                    goal = Some(plans[next].guid.to_lowercase());
                }
                // The change ends, then the waiting presses run in one go.
                plans[start].active = false;
                plans[first].active = true;
                let end = cycle_target(count, Some(first), presses - 1).unwrap_or(first);
                assert_eq!(
                    goal.as_deref(),
                    Some(plans[end].guid.to_lowercase().as_str()),
                    "{count} plans, from {start}, {presses} presses"
                );
            }
        }
    }
    // With no plan heading anywhere, a press starts from the active plan.
    let plans = [false, true].map(|active| tray::Plan {
        guid: String::new(),
        label: String::new(),
        active,
        installed: true,
    });
    assert_eq!(heading(&plans, None), Some(1));
    assert_eq!(heading(&plans, Some("a plan that was removed")), Some(1));
}

#[test]
fn the_screen_waits_until_a_plan_chosen_with_the_key_stays() {
    let start = Instant::now();
    let after = |ms| start + Duration::from_millis(ms);
    let mut hold = ScreenHold::default();
    // Without the key nothing waits.
    assert_eq!(hold.left(start), None);
    hold.start(start);
    assert_eq!(hold.left(start), Some(3001));
    assert_eq!(hold.left(after(2999)), Some(2));
    assert_eq!(hold.left(after(3000)), None);
    assert_eq!(hold.left(after(9000)), None);
    // Another press starts the wait again.
    hold.start(after(2000));
    assert_eq!(hold.left(after(3000)), Some(2001));
    assert_eq!(hold.left(after(5000)), None);
}
