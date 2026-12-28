#[path = "cpu_guard.rs"]
mod cpu_guard;
#[path = "tray.rs"]
pub(crate) mod tray;
use crate::automation::{Config, Engine, Inputs, Move};
use crate::{display, history, keys, power, preferences, watch::Watch};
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
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::{
    INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use winhance_power::{Guid, active_scheme, visit_plans};

// Kept apart from the small display timer IDs and the audit IDs near usize::MAX.
const AUTOMATION_TIMER: usize = 1 << 40;
const PAUSE_TIMER: usize = AUTOMATION_TIMER + 1;
const KEYS_TIMER: usize = AUTOMATION_TIMER + 2;
const PAUSE: Duration = Duration::from_secs(3600);

#[derive(Clone, Debug)]
pub(crate) enum Work {
    Logon,
    /// The plan and what asked for it.
    Select(String, &'static str),
    Refresh(String),
    Audit(String, bool, u64),
    Automate(String, String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WorkStatus {
    Done,
    WaitingForDisplay,
    Corrected,
}

pub(crate) enum Event {
    /// A function key with an action was pressed.
    Key(usize),
    KeyFailed(String),
    Ready,
    PowerChanged(Option<bool>),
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

const KEY_SELECTION: &str = "escolhido com uma tecla";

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
        let loaded = Preferences::read(&self.settings)
            .map_err(|e| e.to_string())
            .and_then(|prefs| Config::read(&prefs.data));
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
        notify_editor(WM_APP + 17);
        match self.keys.action(index) {
            None | Some(keys::Action::Nothing) => {}
            Some(keys::Action::WindowsKey) => match self.keys.toggle_windows_key() {
                Ok(true) => self.tray.inform(
                    "Tecla Windows bloqueada",
                    "Prima a mesma tecla para a desbloquear.",
                ),
                Ok(false) => self.tray.inform(
                    "Tecla Windows desbloqueada",
                    "Volta a funcionar como sempre.",
                ),
                Err(error) => self.tray.notify("Winhance · Teclas", &error),
            },
            Some(keys::Action::NextPlan) => self.next_plan(1),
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

    /// Goes through the plans of the icon menu.
    fn next_plan(&mut self, steps: usize) {
        if self.busy {
            self.pending_steps = self.pending_steps.saturating_add(steps);
            return;
        }
        let prefs = Preferences::read(&self.settings).unwrap_or_default();
        let mut plans = prefs.slots(true);
        plans.retain(|plan| plan.installed);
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
                Work::Select(guid, cause) => {
                    power::select(&path, guid, cause).map(|()| WorkStatus::Done)
                }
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
        self.cycle.attempts += 1;
        self.start_operation(Work::Refresh(plan));
    }

    fn handle(&mut self, event: Event) -> bool {
        let update_tip = self.native && !matches!(event, Event::Foreground(_) | Event::CpuChanged);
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
        if keep && update_tip {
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
                if self.native {
                    match &work {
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
                            if let Err(e) = result {
                                let mut message = e;
                                if self.guard.plan() == Some(plan.as_str()) {
                                    self.guard.pause();
                                    message.push_str(" Proteção em pausa. Use Reparar ou mude de plano para retomar.");
                                }
                                history::record(&format!(
                                    "Verificação da CPU em {plan} · {message}"
                                ));
                                self.tray.notify("Winhance · CPU", &message);
                                notify_editor(WM_APP + 17);
                            } else if !verify && result == Ok(WorkStatus::Corrected) {
                                notify_editor(WM_APP + 17);
                                history::record(&format!(
                                    "Correção automática: valores da CPU repostos em {}",
                                    plan.parse().map_or(plan.clone(), history::plan_name)
                                ));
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
                    Work::Automate(plan, _) => {
                        self.schedule_cpu(Self::current(), false, 6000);
                        self.automated(&plan, &result);
                        self.cycle.observe(Self::current());
                        self.refresh();
                    }
                    Work::Select(plan, cause) => {
                        // The user decided. Drop an automatic change still waiting.
                        self.automation.pending = None;
                        let current = Self::current();
                        if let Err(error) = &result {
                            history::record(&format!("Falha na seleção do plano {plan} · {error}"));
                            self.tray.notify("Winhance · Energia", error);
                        } else if current.as_deref() == Some(&plan) {
                            self.schedule_cpu(current.clone(), false, 6000);
                            if cause == KEY_SELECTION && self.pending_steps == 0 {
                                let label = plan
                                    .parse()
                                    .map_or_else(|_| plan.clone(), history::plan_name);
                                self.tray.inform("Plano de energia", &label);
                            }
                        }
                        self.cycle.observe(current);
                        self.refresh();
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
                if !self.busy && self.exit_action.is_none() && self.pending_steps > 0 {
                    let steps = std::mem::take(&mut self.pending_steps);
                    self.next_plan(steps);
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
                match self.tray.show_menu(&plans, pt, self.busy, automation) {
                    tray::Selection::PauseHour => self.pause(Some(PAUSE)),
                    tray::Selection::Pause => self.pause(None),
                    tray::Selection::Resume => self.unpause(),
                    tray::Selection::Open => self.exit_action = Some(ExitAction::Open),
                    tray::Selection::Close => self.exit_action = Some(ExitAction::Close),
                    tray::Selection::Plan(guid) => {
                        self.start_operation(Work::Select(guid, "escolhido no ícone"))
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
    use std::time::Instant;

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
