//! What each control does. Windows is only changed through the power, display,
//! plans, rules and options modules, which verify and save.
use super::*;
use crate::model::{Screen, Snapshot};
use crate::pages::{FILTERS, Page};
use crate::rules::Change;
use crate::software::{self, Event, Task, Way};
use crate::theme::Tone;
use crate::tweaks;
use crate::ui::{Choice, choice};
use serde_json::json;
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use winhance_power::Guid;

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
    CloseNotice,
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
    AddOpen,
    AddFile,
    Theme,
    Startup,
    Slot(usize),
    Export(Option<Guid>),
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
                | Self::CloseNotice
                | Self::Edit(_)
                | Self::Invalid(_)
        )
    }
}

impl Cmd {
    fn only_opens_a_menu(&self) -> bool {
        matches!(
            self,
            Self::PickPlan
                | Self::Choose(..)
                | Self::PickTweak(_)
                | Self::PickFilter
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
}

thread_local! {
    static QUEUE: RefCell<VecDeque<(Cmd, usize)>> = const { RefCell::new(VecDeque::new()) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static FAILURES: Cell<u32> = const { Cell::new(0) };
}
/// How many commands failed since the window opened.
pub fn failures() -> u32 {
    FAILURES.get()
}
pub fn post(cmd: Cmd, anchor: HWND) {
    let next = (cmd, anchor as usize);
    // Fast typing and repeated news only need the last state once.
    let repeats = matches!(next.0, Cmd::Search | Cmd::Sync(_) | Cmd::AppNews);
    if repeats && QUEUE.with_borrow(|q| q.back() == Some(&next)) {
        return;
    }
    QUEUE.with_borrow_mut(|q| q.push_back(next));
    unsafe { PostMessageW(main_window(), WM_APP + 20, 0, 0) };
}
/// Menus and dialogs run their own message loop, so nested calls only queue.
pub fn drain(main: HWND) {
    if BUSY.replace(true) {
        return;
    }
    while let Some((cmd, anchor)) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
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
    if let Cmd::Tweak(id, state) = cmd {
        with(|app| app.data.tweaks.pretend(id, *state));
        notice(Tone::Good, format!("Simulado: {id} = {state}"));
        refresh_window(main, true);
    }
}

pub fn preferences_path() -> Result<PathBuf, String> {
    Ok(tray::local_app_data()
        .map_err(|e| e.to_string())?
        .join("Winhance/Config/UserPreferences.json"))
}

/// Reads everything again. The edited plan follows the active one.
pub fn capture(fresh_screens: bool) {
    let (editing, screens) = with(|app| {
        let editing = app.data.editing.filter(|id| Some(*id) != app.data.active);
        let screens = (!fresh_screens).then(|| std::mem::take(&mut app.data.screens));
        (editing, screens)
    });
    let data = Snapshot::capture(editing, screens);
    with(|app| app.data = data);
}

fn run(main: HWND, cmd: Cmd, anchor: HWND) {
    let page = with(|app| app.page);
    let keep = !matches!(cmd, Cmd::Go(_) | Cmd::Edit(_) | Cmd::Search | Cmd::Tab(_));
    let quiet = matches!(cmd, Cmd::Sync(_) | Cmd::Search | Cmd::AppNews | Cmd::Tab(_));
    // The note about running work stays until the work ends.
    if !quiet && with(|app| app.apps.work.is_none()) {
        with(|app| app.notice = None);
    }
    let focus = unsafe { GetFocus() };
    match execute(main, cmd, anchor) {
        Ok(Outcome::Nothing | Outcome::Redraw) => {}
        Ok(Outcome::Done(text)) => {
            capture(false);
            notice(Tone::Good, text);
        }
        Ok(Outcome::DoneWithScreens(text)) => {
            capture(true);
            notice(Tone::Good, text);
        }
        Err(error) => {
            FAILURES.set(FAILURES.get() + 1);
            capture(false);
            notice(Tone::Bad, error);
        }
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
        with(|app| app.notice = Some((tone, text)));
    }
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

fn set_value(plan: Guid, id: &str, side: Option<bool>, value: u32) -> Result<(), String> {
    let active = required_active()?;
    let setting = with(|app| app.data.settings.iter().find(|s| s.id == id).cloned())
        .ok_or("Definição indisponível")?;
    if with(|app| app.data.editing) != Some(plan) {
        return Err("O plano mudou entretanto. Confirme o valor e volte a guardar.".into());
    }
    let path = preferences_path()?;
    if plan == active {
        power::change(&path, plan, &setting, side, value)
    } else {
        power::change_other(&path, active, plan, &setting, side, value)
    }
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
    let remembered = power::activate_plan(&path, before, plan, force)?;
    // The tray applies the screen rate. Without it, this window does.
    if plan != before && unsafe { FindWindowW(w!("WinhanceRustResidentV1"), null()) }.is_null() {
        display::apply_saved(&path, &plan.to_string())
            .map_err(|e| format!("O plano está ativo, mas o ecrã não mudou. {e}"))?;
    }
    let mut text = format!("{} está ativo.", name_of(plan));
    if force {
        text += " Os valores guardados foram confirmados.";
    }
    if !remembered {
        text += " Não faz parte dos atalhos, por isso não é reposto ao iniciar sessão.";
    }
    Ok(Outcome::DoneWithScreens(text))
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
        None => options::export_all(main, &path)?,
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
            with(|app| app.explorer |= change.explorer);
            return done(&change.text);
        }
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
        Cmd::Software(task, id) => return software_task(main, task, id),
        Cmd::AppNews => app_news(),
        Cmd::Edit(plan) => {
            let screens = with(|app| std::mem::take(&mut app.data.screens));
            let data = Snapshot::capture(Some(plan), Some(screens));
            with(|app| {
                app.data = data;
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
        Cmd::Sync(screens) => capture(screens),
        Cmd::CloseNotice => {}
        Cmd::Invalid(max) => {
            return Err(format!(
                "Escreva um número de 0 a {max}. O valor anterior foi mantido."
            ));
        }
        Cmd::Activate(plan) => return activate(plan, false),
        Cmd::Manage(plan) => return manage(main, anchor, plan),
        Cmd::Repair(plan) => {
            power::repair(&preferences_path()?, required_active()?, plan)?;
            return done(&format!(
                "O processador voltou aos valores guardados em {}.",
                name_of(plan)
            ));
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
            set_value(plan, id, Some(ac), value)?;
            let title = catalog::find(id).map_or("", |entry| &entry.title);
            return done(&saved_text(plan, title));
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
            for (ac, value) in [(true, wanted[0]), (false, wanted[1])] {
                if setting.side(ac).is_some()
                    && setting.side(ac) != value
                    && let Some(value) = value
                {
                    set_value(plan, id, Some(ac), value)?;
                }
            }
            return done(&saved_text(plan, setting.title));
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
        Cmd::Import => return Ok(finished(options::import(main, &preferences_path()?)?)),
        Cmd::Recover => return Ok(finished(options::recover(main, &preferences_path()?)?)),
        Cmd::Quick => return quick(main, anchor),
        Cmd::More => return more(main, anchor),
    }
    Ok(Outcome::Redraw)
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

fn more(main: HWND, anchor: HWND) -> Result<Outcome, String> {
    let mut items = vec![
        choice(format!("Versão {}", options::VERSION), false),
        choice("Procurar novas versões no GitHub", false),
        choice("", false),
        choice("Histórico de energia", false),
        choice("Histórico de opções e aplicações", false),
        choice("Comparar os planos com o Windows…", false),
        choice("", false),
        choice("Sair do Winhance e fechar o ícone", false),
    ];
    items[0].enabled = false;
    match ui::menu(main, anchor, true, &items) {
        Some(1) => options::open_target(main, options::RELEASES)?,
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
        Some(7) => unsafe {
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
