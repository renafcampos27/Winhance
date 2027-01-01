//! What each control does. Windows is only changed through the power, display,
//! plans, rules and options modules, which verify and save.
use super::*;
use crate::mode;
use crate::model::{Screen, Snapshot};
use crate::pages::{self, FILTERS, Page};
use crate::rules::Change;
use crate::saver;
use crate::software::{self, Event, Task, Way};
use crate::theme::Tone;
use crate::tweaks;
use crate::ui::{Choice, choice};
use crate::versions;
use serde_json::json;
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;
use winhance_power::{Guid, overlay};

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Go(Page),
    More,
    Quick,
    PickPlan,
    Search,
    Refresh,
    /// Another process changed something. The flag also reads the screens again.
    Sync(bool),
    /// The reading that followed is ready.
    Fresh,
    CloseNotice,
    /// Puts back what the last change of an option changed.
    Undo,
    /// The work on the other thread ended.
    JobDone,
    PickMode,
    /// The power mode of Windows, by its place in the list.
    Mode(usize),
    /// The plan that is being activated is in use. The number says which work it was.
    PlanSeen(usize),
    /// When the energy saver of Windows turns on, in one plan and for one source.
    PickSaver(Guid, saver::Part, bool),
    Saver(Guid, saver::Part, bool, u32),
    /// Settings without effect on this processor: shown or not.
    ShowIdle,
    /// The answer about newer versions.
    VersionsSeen,
    /// The apps that the search found.
    SeeApps,
    /// The energy page of the Windows settings.
    WindowsPower,
    /// Windows reports other processor values in use.
    ModeSeen,
    Activate(Guid),
    Edit(Guid),
    Manage(Guid),
    Repair(Guid),
    New,
    Preference(&'static str),
    /// An option of the whole PC. Windows asks for administrator rights.
    System(&'static str, bool),
    Tab(usize),
    Tweak(&'static str, usize),
    PickTweak(&'static str),
    RestartExplorer,
    PickFilter,
    /// Which options a page lists: all, or only those that differ.
    PickShow,
    /// Scrolls to one of the groups of the page.
    Jump,
    /// The icon got a function key.
    KeySeen,
    /// The list of keyboard shortcuts.
    Help,
    Software(Task, &'static str),
    /// The background lists or an installation have news.
    AppNews,
    Value(Guid, &'static str, bool),
    Set(Guid, &'static str, bool, u32),
    Choose(Guid, &'static str, bool),
    Suggested(Guid, &'static str, [Option<u32>; 2]),
    Invalid(u32),
    Rate(Guid, String),
    Rule(Change),
    /// Some(true) charger, Some(false) battery, None low battery.
    RulePlan(Option<bool>),
    RuleLevel,
    RuleApp(usize),
    /// What one function key does.
    Key(usize),
    KeysToggle,
    /// The suggested layout, or every original key again.
    KeysAll(bool),
    AddOpen,
    AddFile,
    Theme,
    Startup,
    Slot(usize),
    Export(Option<Guid>),
    PortableBackup,
    Import,
    Recover,
}
impl Cmd {
    pub fn with_value(self, value: u32) -> Self {
        match self {
            Self::Value(plan, id, ac) => Self::Set(plan, id, ac, value),
            other => other,
        }
    }
    /// Two states of the same switch or button.
    pub fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tweak(a, _), Self::Tweak(b, _))
            | (Self::System(a, _), Self::System(b, _))
            | (Self::Software(_, a), Self::Software(_, b)) => a == b,
            _ => self == other,
        }
    }
    /// Commands that never write, so tests can use them off screen.
    fn harmless(&self) -> bool {
        matches!(
            self,
            Self::Go(_)
                | Self::Tab(_)
                | Self::AppNews
                | Self::Search
                | Self::Refresh
                | Self::Sync(_)
                | Self::Fresh
                | Self::CloseNotice
                | Self::JobDone
                | Self::ModeSeen
                | Self::PlanSeen(_)
                | Self::VersionsSeen
                | Self::ShowIdle
                | Self::SeeApps
                | Self::Edit(_)
                | Self::Invalid(_)
        )
    }
}

impl Cmd {
    /// Writes plans or preferences, which wait for each other.
    fn needs_power(&self) -> bool {
        matches!(
            self,
            Self::Activate(_)
                | Self::Mode(_)
                | Self::PickMode
                | Self::PickSaver(..)
                | Self::Saver(..)
                | Self::Manage(_)
                | Self::Repair(_)
                | Self::New
                | Self::Preference(_)
                | Self::Value(..)
                | Self::Set(..)
                | Self::Choose(..)
                | Self::Suggested(..)
                | Self::Rate(..)
                | Self::Rule(_)
                | Self::RulePlan(_)
                | Self::RuleLevel
                | Self::RuleApp(_)
                | Self::Key(_)
                | Self::KeysToggle
                | Self::KeysAll(_)
                | Self::AddOpen
                | Self::AddFile
                | Self::Theme
                | Self::Slot(_)
                | Self::Import
                | Self::Recover
        )
    }
    fn only_opens_a_menu(&self) -> bool {
        matches!(
            self,
            Self::PickPlan
                | Self::PickMode
                | Self::PickSaver(..)
                | Self::Choose(..)
                | Self::PickTweak(_)
                | Self::PickFilter
                | Self::PickShow
                | Self::Jump
                | Self::Help
                | Self::Key(_)
                | Self::Quick
                | Self::More
        )
    }
}

enum Outcome {
    Nothing,
    /// Only the window changes.
    Redraw,
    /// Windows or the preferences changed.
    Done(String),
    DoneWithScreens(String),
    /// Off-screen checks see another plan as the active one.
    Simulated(Guid),
    /// An option changed, and this is the way back.
    Changed(String, Vec<(&'static str, usize)>),
}
/// The result, and everything read again after it.
type Work = std::thread::JoinHandle<(Result<Outcome, String>, Snapshot)>;
/// The work is over and the reading began. What changes from here on may be missed.
static READING: AtomicBool = AtomicBool::new(false);

thread_local! {
    static QUEUE: RefCell<VecDeque<(Cmd, usize)>> = const { RefCell::new(VecDeque::new()) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static FAILURES: Cell<u32> = const { Cell::new(0) };
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
    /// Choices made while Windows is still busy with the one before.
    static MISSED: Cell<bool> = const { Cell::new(false) };
    /// Counts the works, so that late news of an earlier one is not mixed up.
    static JOB: Cell<usize> = const { Cell::new(0) };
    static HELD: RefCell<Vec<Cmd>> = const { RefCell::new(Vec::new()) };
}
/// Changing a plan or the mode takes Windows seconds. The window goes on meanwhile.
fn start(
    main: HWND,
    text: String,
    work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
) -> Result<Outcome, String> {
    let window = main as usize;
    let editing = edited_apart();
    READING.store(false, Relaxed);
    let thread = std::thread::Builder::new()
        .spawn(move || {
            let result = work();
            READING.store(true, Relaxed);
            // Windows can still be slow now, so this is not left to the window either.
            let mut data = Snapshot::capture(editing, None);
            if let Ok(Outcome::Simulated(plan)) = result {
                data.active = Some(plan);
                data.editing = editing.or(data.active);
            }
            unsafe { PostMessageW(window as HWND, WM_APP + 22, 0, 0) };
            (result, data)
        })
        .map_err(|e| e.to_string())?;
    WORK.set(Some(thread));
    JOB.set(JOB.get() + 1);
    with(|app| app.job = Some(text.clone()));
    notice(Tone::Accent, text);
    Ok(Outcome::Redraw)
}
/// True when the command has to wait for the work that is running.
fn hold(cmd: &Cmd) -> bool {
    // Windows answers no question about plans while it changes one, and the window
    // would stand still with it. Everything is read again when the work ends.
    if matches!(cmd, Cmd::Sync(_) | Cmd::ModeSeen) && with(|app| app.job.is_some()) {
        if READING.load(Relaxed) {
            MISSED.set(true);
        }
        return true;
    }
    let Some(text) = with(|app| app.job.clone()).filter(|_| cmd.needs_power()) else {
        return false;
    };
    let next = match cmd {
        // Only the last plan counts. A typed value is never lost.
        Cmd::Activate(plan) => {
            HELD.with_borrow_mut(|held| {
                held.retain(|cmd| !matches!(cmd, Cmd::Activate(_)));
                held.push(cmd.clone());
            });
            format!("{text} Segue-se {}.", name_of(*plan))
        }
        Cmd::Set(..) => {
            HELD.with_borrow_mut(|held| held.push(cmd.clone()));
            format!("{text} O valor é guardado a seguir.")
        }
        _ => format!("{text} Espere um momento."),
    };
    notice(Tone::Accent, next);
    true
}
/// Takes the result of the work and lets the waiting choices follow.
fn job_done() -> Result<Outcome, String> {
    let Some(work) = WORK.take() else {
        return Ok(Outcome::Nothing);
    };
    let result = work.join();
    let other = edited_apart();
    with(|app| (app.job, app.early) = (None, None));
    let result = match result {
        Ok((result, data)) => {
            show(data);
            // Another plan was opened for editing in the meantime.
            if edited_apart() != other {
                with(|app| app.data.editing = other);
                capture(false);
            }
            result
        }
        Err(_) => {
            capture(true);
            Err("A mudança parou a meio. Confirme o plano ativo.".into())
        }
    };
    if MISSED.take() {
        post(Cmd::Sync(true), null_mut());
    }
    for cmd in HELD.take() {
        post(cmd, null_mut());
    }
    result
}
/// Before the window closes: nothing that was started or typed is left behind.
pub fn finish(main: HWND) {
    while with(|app| app.job.is_some()) {
        post(Cmd::JobDone, null_mut());
        drain(main);
        if BUSY.get() {
            return;
        }
    }
}
/// How many commands failed since the window opened.
pub fn failures() -> u32 {
    FAILURES.get()
}
pub fn post(cmd: Cmd, anchor: HWND) {
    let next = (cmd, anchor as usize);
    // Fast typing and repeated news only need the last state once.
    let repeats = matches!(
        next.0,
        Cmd::Search | Cmd::Sync(_) | Cmd::Fresh | Cmd::ModeSeen | Cmd::AppNews
    );
    if repeats && QUEUE.with_borrow(|q| q.back() == Some(&next)) {
        return;
    }
    QUEUE.with_borrow_mut(|q| q.push_back(next));
    unsafe { PostMessageW(main_window(), WM_APP + 20, 0, 0) };
}
/// Looks again whether the mouse button was released.
pub const PRESSED_TIMER: usize = 1;
/// Menus and dialogs run their own message loop, so nested calls only queue.
pub fn drain(main: HWND) {
    if BUSY.replace(true) {
        return;
    }
    while let Some((cmd, anchor)) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        let from_outside = matches!(
            cmd,
            Cmd::Sync(_)
                | Cmd::Fresh
                | Cmd::ModeSeen
                | Cmd::PlanSeen(_)
                | Cmd::JobDone
                | Cmd::AppNews
        );
        // Building the page again between press and release would lose the click.
        if from_outside && unsafe { IsChild(main, GetCapture()) } != 0 {
            QUEUE.with_borrow_mut(|q| q.push_front((cmd, anchor)));
            unsafe { SetTimer(main, PRESSED_TIMER, 30, None) };
            break;
        }
        let news = matches!(cmd, Cmd::Sync(_) | Cmd::ModeSeen);
        if hold(&cmd) {
            if !news {
                refresh_window(main, true);
            }
            continue;
        }
        let menus = test_option("--menus").is_some() && cmd.only_opens_a_menu();
        if offscreen() && !cmd.harmless() && !menus {
            if test_option("--simulate").is_some() {
                simulate(main, &cmd);
            }
            continue;
        }
        run(main, cmd, anchor as HWND);
    }
    BUSY.set(false);
}

/// Off-screen checks see the window after a change without changing Windows.
fn simulate(main: HWND, cmd: &Cmd) {
    // A reading on its way would show the real state again.
    LATER.set(None);
    if let Cmd::Tweak(id, state) = cmd {
        let undo = with(|app| {
            let plan = app.data.tweaks.plan(id, *state);
            let undo = tweaks::way_back(&app.data.tweaks, &plan);
            for (tweak, state) in plan {
                app.data.tweaks.pretend(&tweak.id, state);
            }
            undo
        });
        notice(Tone::Good, format!("Simulado: {id} = {state}"));
        with(|app| app.undo = undo);
        refresh_window(main, true);
    }
    if *cmd == Cmd::Undo {
        with(|app| {
            for (id, state) in std::mem::take(&mut app.undo) {
                app.data.tweaks.pretend(id, state);
            }
        });
        notice(Tone::Good, "Simulado: anulado".into());
        refresh_window(main, true);
    }
    if let Cmd::Mode(index) = cmd {
        with(|app| app.data.mode.as_mut().map(|mode| mode.pretend(*index)));
        notice(Tone::Good, "Simulado".into());
        refresh_window(main, true);
    }
    if let Cmd::Activate(plan) = cmd {
        let name = name_of(*plan);
        let plan = *plan;
        let (window, job) = (main as usize, JOB.get() + 1);
        GOAL.set(Some(plan));
        let _ = start(main, format!("A mudar para {name}…"), move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            unsafe { PostMessageW(window as HWND, WM_APP + 24, job, 0) };
            std::thread::sleep(std::time::Duration::from_millis(1100));
            Ok(Outcome::Simulated(plan))
        });
        refresh_window(main, true);
    }
    if matches!(cmd, Cmd::KeysAll(_) | Cmd::KeysToggle) {
        with(|app| {
            let mut config = keys::Config::read(&app.data.prefs.data);
            match cmd {
                Cmd::KeysAll(true) => config.keys = keys::Config::suggestion_beside(&config.keys),
                Cmd::KeysAll(false) => config.keys = Default::default(),
                _ => config.enabled = !config.enabled,
            }
            app.data.prefs.data[keys::KEY] = config.value();
        });
        notice(Tone::Good, "Simulado".into());
        refresh_window(main, true);
    }
}

pub fn preferences_path() -> Result<PathBuf, String> {
    Ok(tray::local_app_data()
        .map_err(|e| e.to_string())?
        .join("Winhance/Config/UserPreferences.json"))
}

/// The plan being edited when it is not the active one.
fn edited_apart() -> Option<Guid> {
    with(|app| app.data.editing.filter(|id| Some(*id) != app.data.active))
}
/// Reads everything again. The edited plan follows the active one.
pub fn capture(fresh_screens: bool) {
    let editing = edited_apart();
    let screens = with(|app| (!fresh_screens).then(|| std::mem::take(&mut app.data.screens)));
    let mode = with(|app| app.data.mode.clone());
    show(Snapshot::capture_now(editing, screens, mode));
}
/// What was read before this moment is old now.
fn show(mut data: Snapshot) {
    TURN.set(TURN.get() + 1);
    // These two come by themselves and can be newer than the reading.
    data.source = crate::model::power_source();
    if let Some(mode) = &mut data.mode {
        mode.take_reports();
    }
    with(|app| (app.data, app.read) = (data, Instant::now()));
}
/// The same without holding the window. With a busy PC it can take a second.
fn capture_later(main: HWND, fresh_screens: bool) {
    if let Some(waiting) = LATER.get() {
        // One more after this one, because it may have missed the news.
        LATER.set(Some(Later {
            again: Some(fresh_screens || waiting.again == Some(true)),
            ..waiting
        }));
        return;
    }
    let editing = edited_apart();
    let screens = with(|app| {
        // Coming back to the window meanwhile starts no second reading.
        app.read = Instant::now();
        (!fresh_screens).then(|| app.data.screens.clone())
    });
    LATER.set(Some(Later {
        turn: TURN.get(),
        screens: fresh_screens,
        again: None,
    }));
    let window = main as usize;
    let thread = std::thread::Builder::new().spawn(move || {
        let data = Snapshot::capture(editing, screens);
        if let Ok(mut ready) = FRESH.lock() {
            *ready = Some(data);
        }
        unsafe { PostMessageW(window as HWND, WM_APP + 23, 0, 0) };
    });
    if thread.is_err() {
        LATER.set(None);
        capture(fresh_screens);
    }
}
/// Shows what was read, unless something changed in the window meanwhile.
fn fresh(main: HWND) {
    let data = FRESH.lock().ok().and_then(|mut ready| ready.take());
    let (Some(data), Some(later)) = (data, LATER.take()) else {
        return;
    };
    // The work on the other thread reads everything itself when it ends.
    if with(|app| app.job.is_some()) {
        return;
    }
    if later.turn != TURN.get() {
        return capture_later(main, later.screens || later.again == Some(true));
    }
    show(data);
    if let Some(screens) = later.again {
        capture_later(main, screens);
    }
}
#[derive(Clone, Copy)]
struct Later {
    turn: u32,
    screens: bool,
    /// More news came while reading. True when the screens changed too.
    again: Option<bool>,
}
static FRESH: Mutex<Option<Snapshot>> = Mutex::new(None);
thread_local! {
    /// Counts what the window showed or changed by itself.
    static TURN: Cell<u32> = const { Cell::new(0) };
    static LATER: Cell<Option<Later>> = const { Cell::new(None) };
}

fn run(main: HWND, cmd: Cmd, anchor: HWND) {
    let page = with(|app| app.page);
    let keep = !matches!(cmd, Cmd::Go(_) | Cmd::Edit(_) | Cmd::Search | Cmd::Tab(_));
    let quiet = matches!(
        cmd,
        Cmd::Fresh
            | Cmd::Search
            | Cmd::AppNews
            | Cmd::Tab(_)
            | Cmd::KeySeen
            | Cmd::ModeSeen
            | Cmd::PlanSeen(_)
            | Cmd::Undo
    );
    if let Cmd::Sync(screens) = cmd {
        // The page is built again when there is something new.
        return capture_later(main, screens);
    }
    if cmd == Cmd::ModeSeen {
        // The reports come while Windows changes the plan and answers slowly.
        return capture_later(main, false);
    }
    let sync = cmd == Cmd::Fresh;
    let active = with(|app| app.data.active);
    // The note about running work stays until the work ends.
    let ends = cmd == Cmd::JobDone;
    if !quiet {
        with(|app| {
            app.undo.clear();
            if app.apps.work.is_none() && (app.job.is_none() || ends) {
                app.notice = None;
            }
        });
    }
    let focus = unsafe { GetFocus() };
    // The work on the other thread brings what it read.
    let read = |screens| {
        if !ends {
            capture(screens);
        }
    };
    match execute(main, cmd, anchor) {
        Ok(Outcome::Nothing | Outcome::Redraw) => {}
        Ok(Outcome::Done(text)) => {
            read(false);
            notice(Tone::Good, text);
        }
        Ok(Outcome::DoneWithScreens(text)) => {
            read(true);
            notice(Tone::Good, text);
        }
        Ok(Outcome::Simulated(plan)) => {
            notice(Tone::Good, format!("Simulado: {}", name_of(plan)));
        }
        Ok(Outcome::Changed(text, undo)) => {
            // The new states are shown already. The rest follows by itself.
            capture_later(main, false);
            notice(Tone::Good, text);
            with(|app| app.undo = undo);
        }
        Err(error) => {
            FAILURES.set(FAILURES.get() + 1);
            if ends {
                // The message goes away with the next click, the history keeps it.
                crate::history::record(&format!("Falha na janela · {error}"));
            }
            read(false);
            notice(Tone::Bad, error);
        }
    }
    if sync {
        with(|app| {
            // The plan changed elsewhere, so "X está ativo" is no longer true.
            let old = app.data.active != active && app.apps.work.is_none();
            if old && app.notice.as_ref().is_some_and(|n| n.0 == Tone::Good) {
                app.notice = None;
                app.undo.clear();
            }
        });
    }
    refresh_window(main, keep && page == with(|app| app.page));
    // Dialogs and the authorization request leave no control in use.
    unsafe {
        let now = GetFocus();
        if (now.is_null() || now == main) && IsChild(main, focus) != 0 {
            ui::focus_still(focus);
        }
    }
}
fn notice(tone: Tone, text: String) {
    if !text.is_empty() {
        with(|app| {
            app.notice = Some((tone, text));
            app.undo.clear();
        });
    }
}

fn versions_seen(main: HWND) -> Result<Outcome, String> {
    match versions::take() {
        None => {}
        Some(Err(error)) => return Err(error),
        Some(Ok(versions::Answer::Newest)) => {
            let own = options::VERSION;
            notice(Tone::Good, format!("Tem a versão mais recente, {own}."));
        }
        Some(Ok(versions::Answer::Newer { version, page })) => {
            let own = options::VERSION;
            let text = format!(
                "Há uma versão mais recente: {version}.\nTem a {own}.\n\nQuer abrir a página do instalador no GitHub?"
            );
            if options::confirm(main, &text) {
                options::open_target(main, &page)?;
            }
        }
    }
    Ok(Outcome::Redraw)
}
/// Shows the states that Windows confirmed after a change.
fn take_states(change: &tweaks::Done) {
    TURN.set(TURN.get() + 1);
    with(|app| {
        app.explorer |= change.explorer;
        app.data.tweaks = change.now.clone();
    });
}

fn plan_names() -> Vec<(Guid, String)> {
    with(|app| {
        app.data
            .plans
            .iter()
            .map(|plan| (plan.id, plan.name.clone()))
            .collect()
    })
}
fn name_of(id: Guid) -> String {
    with(|app| app.data.plan(id).map(|p| p.name.clone())).unwrap_or_default()
}
/// Lists the plans, optionally with a first entry that clears the choice.
fn pick_plan(
    main: HWND,
    anchor: HWND,
    current: Option<Guid>,
    none: Option<&str>,
) -> Option<Option<Guid>> {
    let plans = plan_names();
    let mut items: Vec<Choice> = none
        .map(|text| choice(text, current.is_none()))
        .into_iter()
        .collect();
    items.extend(
        plans
            .iter()
            .map(|(id, name)| choice(name.clone(), current == Some(*id))),
    );
    let index = ui::menu(main, anchor, false, &items)?;
    match index.checked_sub(usize::from(none.is_some())) {
        Some(index) => plans.get(index).map(|plan| Some(plan.0)),
        None => Some(None),
    }
}
fn required_active() -> Result<Guid, String> {
    with(|app| app.data.active).ok_or("O Windows não devolveu o plano ativo.".into())
}

/// Saves one or two sides of a setting. The icon can have the plans for some seconds
/// and Windows is slow to take a value, so the window does not wait for either.
fn save_values(
    main: HWND,
    plan: Guid,
    id: &str,
    values: Vec<(bool, u32)>,
) -> Result<Outcome, String> {
    let active = required_active()?;
    let setting = with(|app| app.data.settings.iter().find(|s| s.id == id).cloned())
        .ok_or("Definição indisponível")?;
    if with(|app| app.data.editing) != Some(plan) {
        return Err("O plano mudou entretanto. Confirme o valor e volte a guardar.".into());
    }
    let path = preferences_path()?;
    let text = saved_text(plan, setting.title);
    start(
        main,
        format!("A guardar “{}”…", setting.title),
        move || {
            for (ac, value) in values {
                if plan == active {
                    power::change(&path, plan, &setting, Some(ac), value)?;
                } else {
                    power::change_other(&path, active, plan, &setting, Some(ac), value)?;
                }
            }
            Ok(Outcome::Done(text))
        },
    )
}
fn saved_text(plan: Guid, title: &str) -> String {
    let active = with(|app| app.data.active) == Some(plan);
    if active {
        format!("{title}: confirmado pelo Windows e guardado.")
    } else {
        format!(
            "{title}: guardado em {}, sem ativar o plano.",
            name_of(plan)
        )
    }
}

fn activate(plan: Guid, force: bool) -> Result<Outcome, String> {
    let before = required_active()?;
    let path = preferences_path()?;
    let keep = keeps_values(plan);
    let name = name_of(plan);
    if plan != before {
        watch_for(plan);
    }
    start(
        main_window(),
        format!("A mudar para {name}…"),
        move || {
            let remembered = power::activate_plan(&path, before, plan, force)?;
            // The tray applies the screen rate. Without it, this window does.
            if plan != before
                && unsafe { FindWindowW(w!("WinhanceRustResidentV1"), null()) }.is_null()
            {
                display::apply_saved(&path, &plan.to_string())
                    .map_err(|e| format!("O plano está ativo, mas o ecrã não mudou. {e}"))?;
            }
            // Windows can insist on its own processor values. The chosen plan stays then,
            // and the values follow. Without a profile there is nothing to put back.
            if keep {
                settle(plan, &path, 1).map_err(|error| {
                format!("{name} está ativo, mas o Windows não aceitou os valores guardados do processador. {error}")
            })?;
            }
            let mut text = format!("{name} está ativo.");
            if force {
                text += " Os valores guardados foram confirmados.";
            }
            if !remembered {
                text += " Não faz parte dos atalhos, por isso não é reposto ao iniciar sessão.";
            }
            Ok(Outcome::DoneWithScreens(text))
        },
    )
}

/// Tells the window as soon as Windows uses the plan. Checking its values takes
/// seconds more. On a thread of its own, because Windows answers slowly meanwhile.
fn watch_for(plan: Guid) {
    let (window, job) = (main_window() as usize, JOB.get() + 1);
    let _ = std::thread::Builder::new().spawn(move || {
        let end = Instant::now() + std::time::Duration::from_secs(10);
        while Instant::now() < end {
            if winhance_power::active_scheme() == Ok(plan) {
                unsafe { PostMessageW(window as HWND, WM_APP + 24, job, 0) };
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    });
    GOAL.set(Some(plan));
}
/// Says that the plan is in use. If the check then fails, its message takes this one's place.
fn plan_seen(job: usize) {
    let Some(plan) = GOAL.get().filter(|_| job == JOB.get()) else {
        return;
    };
    if with(|app| app.job.is_none()) {
        return;
    }
    let text = format!(
        "{} está ativo. A confirmar os valores guardados…",
        name_of(plan)
    );
    with(|app| (app.job, app.early) = (Some(text.clone()), Some(plan)));
    let waiting = HELD.with_borrow(|held| !held.is_empty());
    // What waits was announced already and is the later news.
    if !waiting {
        notice(Tone::Good, text);
    }
}
thread_local! {
    static GOAL: Cell<Option<Guid>> = const { Cell::new(None) };
}

fn change_saver(
    main: HWND,
    plan: Guid,
    part: saver::Part,
    ac: bool,
    value: u32,
) -> Result<Outcome, String> {
    let active = required_active()? == plan;
    let path = preferences_path()?;
    let keep = active && keeps_values(plan);
    let text = format!("A guardar “{}”…", part.title());
    start(main, text, move || {
        saver::write(plan, part, ac, value)?;
        if active {
            // Windows takes a changed value when the plan is activated again.
            power::activate_again(plan)?;
            if keep {
                settle(plan, &path, 1)?;
            }
        }
        let source = if ac { "na corrente" } else { "na bateria" };
        Ok(Outcome::Done(format!(
            "{}: {}, {source}. Guardado no Windows, neste plano.",
            part.title(),
            part.label(value)
        )))
    })
}

/// The plan has saved values and the person wants them kept.
fn keeps_values(plan: Guid) -> bool {
    with(|app| {
        let saved = app.data.plan(plan).is_some_and(|plan| plan.has_profile);
        saved && app.data.prefs.enabled("ReapplySavedPowerValues")
    })
}
/// The mode of Windows lies over the plan. Going to Balanced makes Windows write
/// its own minimum in the plan, so the saved values follow.
fn change_mode(main: HWND, index: usize) -> Result<Outcome, String> {
    let plan = required_active()?;
    let path = preferences_path()?;
    let keep = keeps_values(plan);
    let old = with(|app| app.data.mode.as_ref().map(|mode| mode.name()));
    let name = mode::CHOICES[index].0;
    let text = format!("A mudar o modo de energia para {name}…");
    start(main, text, move || {
        mode::set(index)?;
        crate::history::option(&format!(
            "Modo de energia do Windows: {} → {name}",
            old.unwrap_or("Outro")
        ));
        if keep {
            settle(plan, &path, 2).map_err(|error| {
                format!(
                    "O modo mudou, mas o Windows não aceitou os valores guardados do plano. {error}"
                )
            })?;
        }
        // The plan may not use modes, or the energy saver may decide.
        let over = overlay::effective().unwrap_or(overlay::NONE);
        if over != overlay::NONE && overlay::saver() {
            return Ok(Outcome::Done(format!(
                "Modo de energia: {name}. Só conta quando a Poupança de energia do Windows se desligar."
            )));
        }
        if index == mode::PLAN_VALUES && over != overlay::NONE {
            return Err("O modo mudou, mas o Windows continua a passar por cima do plano.".into());
        }
        Ok(Outcome::Done(format!("Modo de energia: {name}.")))
    })
}
/// Puts the saved processor values back until Windows keeps them. After a change
/// Windows writes its own a little later, so `looks` says how often in a row they
/// have to be right.
fn settle(plan: Guid, path: &Path, looks: u32) -> Result<(), String> {
    let (mut last, mut right) = (String::new(), 0);
    for wait in [0, 300, 300, 600, 1200] {
        let least = if looks > 1 { 300 } else { 0 };
        std::thread::sleep(std::time::Duration::from_millis(wait.max(least)));
        if !crate::model::drifted(plan) {
            right += 1;
            if right == looks {
                return Ok(());
            }
            continue;
        }
        right = 0;
        // The icon does the same. Whoever is first, the values are checked again.
        last = power::repair(path, plan, plan).err().unwrap_or_default();
    }
    if crate::model::drifted(plan) {
        Err(last)
    } else {
        Ok(())
    }
}

fn manage(main: HWND, anchor: HWND, plan: Guid) -> Result<Outcome, String> {
    let (profile, active) = with(|app| {
        (
            app.data.plan(plan).is_some_and(|p| p.has_profile),
            app.data.active == Some(plan),
        )
    });
    let mut items = vec![
        choice("Mudar o nome…", false),
        choice("Duplicar…", false),
        choice("Exportar este perfil…", false),
        choice("", false),
        choice(
            if active {
                "Reaplicar os valores guardados"
            } else {
                "Ativar e reaplicar os valores guardados"
            },
            false,
        ),
    ];
    items[4].enabled = profile;
    let task = match ui::menu(main, anchor, false, &items) {
        Some(0) => plans::Task::Rename,
        Some(1) => plans::Task::Copy,
        Some(2) => return export(main, Some(plan)),
        Some(4) => return activate(plan, true),
        _ => return Ok(Outcome::Nothing),
    };
    let done = plans::manage(main, &preferences_path()?, plan, &name_of(plan), task)?;
    Ok(finished(done))
}
fn finished(text: Option<&str>) -> Outcome {
    text.map_or(Outcome::Nothing, |text| Outcome::Done(text.into()))
}
fn export(main: HWND, plan: Option<Guid>) -> Result<Outcome, String> {
    let path = preferences_path()?;
    Ok(finished(match plan {
        Some(plan) => options::export_plan(main, &path, plan)?,
        None => options::export_all(main, &path, false)?,
    }))
}

fn execute(main: HWND, cmd: Cmd, anchor: HWND) -> Result<Outcome, String> {
    let done = |text: &str| Ok(Outcome::Done(text.into()));
    match cmd {
        Cmd::Go(page) => {
            ui::clear_search();
            with(|app| {
                app.page = page;
                app.tab = 0;
                app.search.clear();
                // Another page starts with everything, so nothing seems to be missing.
                app.show = pages::Show::All;
            });
        }
        Cmd::Tab(tab) => {
            ui::clear_search();
            with(|app| {
                app.tab = tab;
                app.search.clear();
            });
        }
        Cmd::Tweak(id, state) => {
            let warning = tweaks::find(id).and_then(|tweak| tweak.warning(state));
            if let Some(text) = warning
                && !options::confirm(main, &format!("{text}\n\nQuer continuar?"))
            {
                return Ok(Outcome::Nothing);
            }
            let change = tweaks::change(main, id, state)?;
            take_states(&change);
            return Ok(Outcome::Changed(change.text, change.undo));
        }
        Cmd::Undo => {
            let back = with(|app| app.undo.clone());
            let warning = back
                .iter()
                .find_map(|(id, state)| tweaks::find(id)?.warning(*state));
            if let Some(text) = warning
                && !options::confirm(main, &format!("{text}\n\nQuer continuar?"))
            {
                return Ok(Outcome::Nothing);
            }
            let change = tweaks::undo(main, &back)?;
            take_states(&change);
            return Ok(Outcome::Changed(change.text, Vec::new()));
        }
        Cmd::JobDone => return job_done(),
        Cmd::PickMode => {
            let now = with(|app| app.data.mode.as_ref().and_then(|mode| mode.choice()));
            let items: Vec<_> = mode::CHOICES
                .iter()
                .enumerate()
                .map(|(index, (name, _))| choice(*name, now == Some(index)))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items)
                && now != Some(index)
            {
                return execute(main, Cmd::Mode(index), anchor);
            }
        }
        Cmd::Mode(index) => return change_mode(main, index),
        Cmd::PlanSeen(job) => plan_seen(job),
        Cmd::PickSaver(plan, part, ac) => {
            let now = with(|app| app.data.saver.value(part, ac)).ok_or("Definição indisponível")?;
            let list = part.choices(now);
            let items: Vec<_> = list
                .iter()
                .map(|(value, name)| choice(name.clone(), *value == now))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items)
                && list[index].0 != now
            {
                return execute(main, Cmd::Saver(plan, part, ac, list[index].0), anchor);
            }
        }
        Cmd::Saver(plan, part, ac, value) => return change_saver(main, plan, part, ac, value),
        Cmd::ShowIdle => pages::show_idle(!pages::idle_shown()),
        Cmd::VersionsSeen => return versions_seen(main),
        Cmd::SeeApps => with(|app| (app.page, app.tab) = (Page::Apps, 0)),
        Cmd::WindowsPower => {
            options::open_target(main, "ms-settings:batterysaver")?;
            return Ok(Outcome::Nothing);
        }
        Cmd::ModeSeen => capture_later(main, false),
        Cmd::PickTweak(id) => {
            let tweak = tweaks::find(id).ok_or("Opção desconhecida")?;
            let now = with(|app| app.data.tweaks.get(id));
            let states: Vec<_> = tweak.names().collect();
            let items: Vec<_> = states
                .iter()
                .map(|(state, name)| choice(*name, now == Some(*state)))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items)
                && now != Some(states[index].0)
            {
                return execute(main, Cmd::Tweak(id, states[index].0), anchor);
            }
        }
        Cmd::RestartExplorer => {
            let text = "Reiniciar o Explorador? A barra de tarefas desaparece por instantes e as janelas de pastas são fechadas.";
            if !options::confirm(main, text) {
                return Ok(Outcome::Nothing);
            }
            tweaks::restart_explorer()?;
            with(|app| app.explorer = false);
            return done("O Explorador foi reiniciado.");
        }
        Cmd::PickFilter => {
            let now = with(|app| app.filter);
            let items = FILTERS.map(|filter| choice(filter.name(), filter == now));
            if let Some(index) = ui::menu(main, anchor, false, &items) {
                with(|app| app.filter = FILTERS[index]);
            }
        }
        Cmd::PickShow => {
            let now = with(|app| app.show);
            let items = pages::SHOWS.map(|show| choice(show.name(), show == now));
            if let Some(index) = ui::menu(main, anchor, false, &items) {
                with(|app| app.show = pages::SHOWS[index]);
            }
        }
        Cmd::KeySeen => {}
        Cmd::Jump => {
            let (groups, now) = ui::groups();
            let items: Vec<_> = groups
                .iter()
                .enumerate()
                .map(|(index, name)| choice(name.clone(), index == now))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items) {
                ui::show_group(index);
            }
            return Ok(Outcome::Nothing);
        }
        Cmd::Software(task, id) => return software_task(main, task, id),
        Cmd::AppNews => app_news(),
        Cmd::Edit(plan) => {
            let screens = with(|app| std::mem::take(&mut app.data.screens));
            let mode = with(|app| app.data.mode.clone());
            show(Snapshot::capture_now(Some(plan), Some(screens), mode));
            with(|app| {
                if !app.page.per_plan() {
                    app.page = Page::Energy;
                }
            });
        }
        Cmd::PickPlan => {
            let current = with(|app| app.data.editing);
            if let Some(Some(plan)) = pick_plan(main, anchor, current, None) {
                return execute(main, Cmd::Edit(plan), anchor);
            }
        }
        Cmd::Search => with(|app| app.search = ui::text_of(anchor)),
        Cmd::Refresh => {
            capture(true);
            if with(|app| app.page) == Page::Apps {
                software::scan(main, true);
            }
            notice(Tone::Good, "Valores lidos novamente do Windows.".into());
        }
        Cmd::Sync(screens) => capture_later(main, screens),
        Cmd::Fresh => fresh(main),
        Cmd::CloseNotice => {}
        Cmd::Invalid(max) => {
            return Err(format!(
                "Escreva um número de 0 a {max}. O valor anterior foi mantido."
            ));
        }
        Cmd::Activate(plan) => return activate(plan, false),
        Cmd::Manage(plan) => return manage(main, anchor, plan),
        Cmd::Repair(plan) => {
            let (path, active, name) = (preferences_path()?, required_active()?, name_of(plan));
            let text = format!("A repor os valores guardados em {name}…");
            return start(main, text, move || {
                power::repair(&path, active, plan)?;
                Ok(Outcome::Done(format!(
                    "O processador voltou aos valores guardados em {name}."
                )))
            });
        }
        Cmd::New => {
            let plan = required_active()?;
            let path = preferences_path()?;
            let task = plans::Task::New;
            return Ok(finished(plans::manage(
                main,
                &path,
                plan,
                &name_of(plan),
                task,
            )?));
        }
        Cmd::Preference(key) => {
            let mut edit = editor::Edit::open(&preferences_path()?)?;
            let on = !edit.prefs.enabled(key);
            edit.prefs.data[key] = json!(on);
            edit.persist(&preferences_path()?, || true)?;
            plans::schedule_check();
            return done(if on {
                "Opção ligada."
            } else {
                "Opção desligada."
            });
        }
        Cmd::System(id, on) => {
            system::change(main, id, on)?;
            let title = catalog::find(id).map_or("", |entry| &entry.title);
            return done(&system::done_text(id, title, on));
        }
        Cmd::Value(..) => {}
        Cmd::Set(plan, id, ac, value) => {
            return save_values(main, plan, id, vec![(ac, value)]);
        }
        Cmd::Choose(plan, id, ac) => {
            let setting = with(|app| app.data.settings.iter().find(|s| s.id == id).cloned())
                .ok_or("Definição indisponível")?;
            let items: Vec<_> = setting
                .modes
                .iter()
                .map(|(value, name)| choice(name.clone(), setting.side(ac) == Some(*value)))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items)
                && setting.side(ac) != Some(setting.modes[index].0)
            {
                return execute(main, Cmd::Set(plan, id, ac, setting.modes[index].0), anchor);
            }
        }
        Cmd::Suggested(plan, id, wanted) => {
            let setting = with(|app| app.data.settings.iter().find(|s| s.id == id).cloned())
                .ok_or("Definição indisponível")?;
            let sides = [(true, wanted[0]), (false, wanted[1])].into_iter();
            let changed = sides.filter_map(|(ac, value)| {
                let now = setting.side(ac)?;
                value.filter(|value| *value != now).map(|value| (ac, value))
            });
            return save_values(main, plan, id, changed.collect());
        }
        Cmd::Rate(plan, screen) => return rate(main, anchor, plan, &screen),
        Cmd::Rule(change) => {
            rules::save(&preferences_path()?, change)?;
            return done("Regra guardada.");
        }
        Cmd::RulePlan(source) => {
            let config = with(|app| app.data.rules.clone())?;
            let current = match source {
                Some(true) => config.ac_plan,
                Some(false) => config.battery_plan,
                None => config.low_battery_plan,
            }
            .and_then(|id| id.parse().ok());
            if let Some(plan) = pick_plan(main, anchor, current, Some("Não mudar")) {
                let change = match source {
                    Some(ac) => Change::Source(ac, plan),
                    None => Change::LowPlan(plan),
                };
                return execute(main, Cmd::Rule(change), anchor);
            }
        }
        Cmd::RuleLevel => {
            let now = with(|app| app.data.rules.clone())?.low_battery_percent;
            let items: Vec<_> = rules::LEVELS
                .iter()
                .map(|n| choice(format!("Até {n}%"), now == Some(*n)))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items) {
                let change = Change::LowLevel(rules::LEVELS[index]);
                return execute(main, Cmd::Rule(change), anchor);
            }
        }
        Cmd::RuleApp(index) => {
            let config = with(|app| app.data.rules.clone())?;
            let current = config.apps.get(index).and_then(|app| app.plan.parse().ok());
            if let Some(Some(plan)) = pick_plan(main, anchor, current, None) {
                return execute(main, Cmd::Rule(Change::AppPlan(index, plan)), anchor);
            }
        }
        Cmd::Key(index) => return pick_key(main, anchor, index),
        Cmd::KeysToggle => {
            let on = save_keys(|config| config.enabled = !config.enabled)?.enabled;
            let text = if on {
                "As teclas escolhidas estão a funcionar."
            } else {
                "Todas as teclas voltaram ao normal. As escolhas ficam guardadas."
            };
            return keys_done(text.into(), on);
        }
        Cmd::KeysAll(suggested) => {
            let now = with(|app| keys::Config::read(&app.data.prefs.data)).keys;
            let text = if suggested {
                "Usar a disposição de portátil? Substitui as escolhas que tem agora. A tecla que muda de plano fica como está."
            } else {
                "Repor todas as teclas originais? As escolhas que tem agora são apagadas."
            };
            if now.iter().any(Option::is_some) && !options::confirm(main, text) {
                return Ok(Outcome::Nothing);
            }
            save_keys(|config| {
                config.keys = if suggested {
                    config.enabled = true;
                    keys::Config::suggestion_beside(&config.keys)
                } else {
                    Default::default()
                };
            })?;
            let text = if suggested {
                "A disposição de portátil está em uso."
            } else {
                "Todas as teclas voltaram a ser as originais."
            };
            return keys_done(text.into(), suggested);
        }
        Cmd::AddOpen => {
            let known = with(|app| app.data.rules.clone())?.apps;
            let open: Vec<_> = rules::open_apps()
                .into_iter()
                .filter(|path| !known.iter().any(|app| app.matches(path)))
                .collect();
            if open.is_empty() {
                return Err("Não há outras aplicações abertas para adicionar.".into());
            }
            let items: Vec<_> = open
                .iter()
                .map(|path| choice(automation::file_name(path), false))
                .collect();
            if let Some(index) = ui::menu(main, anchor, false, &items) {
                return add_app(main, anchor, open[index].clone());
            }
        }
        Cmd::AddFile => {
            if let Some(path) = rules::browse(main)? {
                return add_app(main, anchor, path);
            }
        }
        Cmd::Theme => {
            let light = with(|app| app.light);
            let items = [choice("Escuro", !light), choice("Claro", light)];
            if let Some(index) = ui::menu(main, anchor, false, &items)
                && (index == 1) != light
            {
                let path = preferences_path()?;
                let mut edit = editor::Edit::open(&path)?;
                edit.prefs.data["Theme"] = json!(if light { "DarkNative" } else { "LightNative" });
                edit.persist(&path, || true)?;
                with(|app| app.light = !light);
                retheme(main);
                return done("Tema guardado.");
            }
        }
        Cmd::Startup => return Ok(finished(options::toggle_startup(main)?)),
        Cmd::Slot(slot) => {
            let current = with(|app| {
                app.data.prefs.data["TrayPowerPlanGuids"][slot]
                    .as_str()
                    .and_then(|id| id.parse().ok())
            });
            if let Some(Some(plan)) = pick_plan(main, anchor, current, None) {
                options::set_slot(&preferences_path()?, slot, plan)?;
                return done("Atalho guardado.");
            }
        }
        Cmd::Export(plan) => return export(main, plan),
        Cmd::PortableBackup => {
            return Ok(finished(options::export_all(
                main,
                &preferences_path()?,
                true,
            )?));
        }
        Cmd::Import => {
            return Ok(finished(options::import(
                main,
                anchor,
                &preferences_path()?,
            )?));
        }
        Cmd::Recover => {
            return Ok(finished(options::recover(
                main,
                anchor,
                &preferences_path()?,
            )?));
        }
        Cmd::Quick => return quick(main, anchor),
        Cmd::More => return more(main, anchor),
        Cmd::Help => help(main),
    }
    Ok(Outcome::Redraw)
}

/// The tray takes the new keys as soon as they are saved.
fn save_keys(change: impl FnOnce(&mut keys::Config)) -> Result<keys::Config, String> {
    let path = preferences_path()?;
    let mut edit = editor::Edit::open(&path)?;
    let mut config = keys::Config::read(&edit.prefs.data);
    change(&mut config);
    edit.prefs.data[keys::KEY] = config.value();
    edit.persist(&path, || true)?;
    plans::schedule_check();
    Ok(config)
}
fn keys_done(text: String, needed: bool) -> Result<Outcome, String> {
    let tray = unsafe { FindWindowW(w!("WinhanceRustResidentV1"), null()) };
    if needed && tray.is_null() {
        return Err(format!(
            "{text} Só funcionam com o ícone do Winhance aberto. Feche e volte a abrir o Winhance."
        ));
    }
    Ok(Outcome::Done(text))
}
fn pick_key(main: HWND, anchor: HWND, index: usize) -> Result<Outcome, String> {
    let key = keys::name(index);
    let config = with(|app| keys::Config::read(&app.data.prefs.data));
    let now = config.keys.get(index).ok_or("Tecla desconhecida")?.clone();
    let mut items = vec![
        choice(format!("Tecla original ({key})"), now.is_none()),
        choice("", false),
    ];
    let actions = keys::ACTIONS.iter();
    items.extend(actions.map(|row| choice(row.2, now.as_ref() == Some(&row.0))));
    items.push(choice("", false));
    let own = matches!(now, Some(keys::Action::Open(_)));
    if let Some(action) = now.as_ref().filter(|_| own) {
        items.push(choice(action.label(), true));
    }
    items.push(choice("Abrir outra aplicação…", false));
    let last = items.len() - 1;
    let next = match ui::menu(main, anchor, false, &items) {
        None => return Ok(Outcome::Nothing),
        Some(0) => None,
        Some(picked) if picked == last => match rules::browse(main)? {
            Some(path) => Some(keys::Action::Open(path)),
            None => return Ok(Outcome::Nothing),
        },
        Some(picked) => match keys::ACTIONS.get(picked - 2) {
            Some(row) => Some(row.0.clone()),
            None => return Ok(Outcome::Nothing),
        },
    };
    if next == now {
        return Ok(Outcome::Nothing);
    }
    let text = match &next {
        Some(action) => format!("{key}: {}.", action.label()),
        None => format!("{key}: voltou a ser a tecla original."),
    };
    let needed = next.is_some();
    save_keys(|config| config.keys[index] = next)?;
    keys_done(text, needed)
}

fn software_task(main: HWND, task: Task, id: &str) -> Result<Outcome, String> {
    let item = software::find(id).ok_or("Aplicação desconhecida")?;
    if with(|app| app.apps.work.is_some()) {
        return Err("Espere que a operação em curso termine.".into());
    }
    match item.way(task) {
        Way::None => return Ok(Outcome::Nothing),
        Way::Settings => {
            options::open_target(main, "ms-settings:appsfeatures")?;
            return Ok(Outcome::Nothing);
        }
        Way::Site => {
            options::open_target(main, item.site.as_deref().ok_or("Sem página")?)?;
            return Ok(Outcome::Nothing);
        }
        Way::Admin | Way::Winget => {}
    }
    if !options::confirm(main, &item.question(task)) {
        return Ok(Outcome::Nothing);
    }
    software::start(main, item, task)?;
    with(|app| app.apps.work = Some(&item.id));
    let word = if task == Task::Install {
        "instalar"
    } else {
        "remover"
    };
    notice(
        Tone::Accent,
        format!("A {word} {}. Pode continuar a usar a janela.", item.name),
    );
    Ok(Outcome::Redraw)
}
fn app_news() {
    for event in software::take() {
        let end = match &event {
            Event::Finished(item, task, result) => Some((*item, *task, result.clone())),
            _ => None,
        };
        with(|app| app.apps.found.get_or_insert_default().add(event));
        let Some((item, task, result)) = end else {
            continue;
        };
        let wanted = task == Task::Install;
        let seen = with(|app| {
            app.apps.work = None;
            let found = app.apps.found.as_ref();
            found.and_then(|found| found.installed(item))
        });
        let word = if wanted { "instalada" } else { "removida" };
        let name = &item.name;
        let (tone, text) = match result {
            Err(error) => (Tone::Bad, format!("{name}: não ficou {word}. {error}.")),
            Ok(restart) if restart || item.reboot => {
                (Tone::Good, format!("{name}: reinicie o PC para terminar."))
            }
            Ok(_) if seen == Some(!wanted) => (
                Tone::Bad,
                format!("{name}: o pedido terminou, mas o Windows não confirma que ficou {word}."),
            ),
            Ok(_) => (Tone::Good, format!("{name}: {word}.")),
        };
        crate::history::option(&text);
        with(|app| app.notice = None);
        notice(tone, text);
    }
}

fn add_app(main: HWND, anchor: HWND, path: String) -> Result<Outcome, String> {
    // The new entry starts with the active plan and is changed on its own card.
    let plan = required_active()?;
    let name = automation::file_name(&path).to_owned();
    let picked = pick_plan(main, anchor, Some(plan), None).flatten();
    let Some(plan) = picked else {
        return Ok(Outcome::Nothing);
    };
    rules::save(&preferences_path()?, Change::Add(path, plan))?;
    Ok(Outcome::Done(format!(
        "{name} passa a usar {}.",
        name_of(plan)
    )))
}

fn rate(main: HWND, anchor: HWND, plan: Guid, id: &str) -> Result<Outcome, String> {
    let (rates, saved) = with(|app| {
        let screen: Option<&Screen> = app.data.screens.iter().find(|s| s.id == id);
        let saved = app.data.plan(plan).and_then(|p| {
            p.rates
                .iter()
                .find(|(known, _)| known.eq_ignore_ascii_case(id))
                .map(|rate| rate.1)
        });
        (screen.map(|s| s.rates.clone()).unwrap_or_default(), saved)
    });
    if rates.is_empty() {
        return Err("O ecrã já não está disponível. Prima F5.".into());
    }
    let items: Vec<_> = rates
        .iter()
        .map(|hz| choice(format!("{hz} Hz"), saved == Some(*hz)))
        .collect();
    let Some(index) = ui::menu(main, anchor, false, &items) else {
        return Ok(Outcome::Nothing);
    };
    let active = required_active()?;
    display::set_plan_rate(&preferences_path()?, active, plan, id, rates[index])?;
    let hz = rates[index];
    Ok(Outcome::DoneWithScreens(if plan == active {
        format!("{hz} Hz: confirmado pelo Windows e guardado.")
    } else {
        format!(
            "{hz} Hz: guardado para quando {} for ativado.",
            name_of(plan)
        )
    }))
}

fn quick(main: HWND, anchor: HWND) -> Result<Outcome, String> {
    let plan = with(|app| {
        if app.page.per_plan() {
            app.data.editing
        } else {
            app.data.active
        }
    })
    .ok_or("O Windows não devolveu o plano ativo.")?;
    let name = name_of(plan);
    let mut items = vec![
        choice("Atualizar valores\tF5", false),
        choice("Comparar os planos com o Windows…", false),
        choice("", false),
        choice(format!("Reaplicar os valores guardados em {name}"), false),
        choice(format!("Exportar o perfil de {name}…"), false),
    ];
    items[3].enabled = with(|app| app.data.plan(plan).is_some_and(|p| p.has_profile));
    match ui::menu(main, anchor, false, &items) {
        Some(0) => execute(main, Cmd::Refresh, anchor),
        Some(1) => review::show(main).map(|()| Outcome::Nothing),
        Some(3) => activate(plan, true),
        Some(4) => export(main, Some(plan)),
        _ => Ok(Outcome::Nothing),
    }
}

pub const SHORTCUTS: &str = "\
Ctrl+1 a Ctrl+9 e Ctrl+0\tAbrir uma das dez primeiras páginas\n\
Ctrl+vírgula\tAbrir as Definições\n\
Ctrl+Tab\tSecção seguinte da página (com Shift, a anterior)\n\
Ctrl+F\tPesquisar no Winhance\n\
Ctrl+G\tIr para um grupo da página\n\
Esc\tApagar a pesquisa ou repor o número que estava\n\
Seta para cima ou para baixo\tAumentar ou diminuir um número\n\
Enter\tGravar um número ou usar o botão escolhido\n\
Page Up e Page Down\tPercorrer a página\n\
Ctrl+Home e Ctrl+End\tIr para o início ou para o fim da página\n\
F5\tLer tudo outra vez\n\
F1\tMostrar esta lista";
fn help(main: HWND) {
    // A tab is too narrow for two columns here, so each line gets a dash.
    let text = SHORTCUTS.replace('\t', "  —  ");
    unsafe {
        MessageBoxW(
            main,
            wide(&text).as_ptr(),
            w!("Atalhos de teclado"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
fn more(main: HWND, anchor: HWND) -> Result<Outcome, String> {
    let mut items = vec![
        choice(format!("Versão {}", options::VERSION), false),
        choice("Procurar novas versões no GitHub", false),
        choice("", false),
        choice("Histórico de energia", false),
        choice("Histórico de opções e aplicações", false),
        choice("Comparar os planos com o Windows…", false),
        choice("Atalhos de teclado\tF1", false),
        choice("", false),
        choice("Sair do Winhance e fechar o ícone", false),
    ];
    items[0].enabled = false;
    match ui::menu(main, anchor, true, &items) {
        Some(1) => {
            versions::ask(main)?;
            notice(Tone::Accent, "A ver as versões no GitHub…".into());
        }
        Some(3) => {
            let log = history::energy_log().map_err(|e| e.to_string())?;
            if !log.is_file() {
                return Ok(Outcome::Done("Ainda não há mudanças registadas.".into()));
            }
            options::open_target(main, log.to_str().ok_or("Caminho inválido")?)?;
        }
        Some(4) => {
            let log = history::options_log().map_err(|e| e.to_string())?;
            if !log.is_file() {
                return Ok(Outcome::Done("Ainda não há mudanças registadas.".into()));
            }
            options::open_target(main, log.to_str().ok_or("Caminho inválido")?)?;
        }
        Some(5) => review::show(main)?,
        Some(6) => help(main),
        Some(8) => unsafe {
            let tray = FindWindowW(w!("WinhanceRustResidentV1"), null());
            if !tray.is_null() {
                PostMessageW(tray, WM_CLOSE, 0, 0);
            }
            PostMessageW(main, WM_CLOSE, 0, 0);
        },
        _ => {}
    }
    Ok(Outcome::Nothing)
}
