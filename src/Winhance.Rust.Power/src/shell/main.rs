#![windows_subsystem = "windows"]
#[path = "../resident/automation.rs"]
mod automation;
mod editor;
#[path = "../resident/history.rs"]
mod history;
#[path = "../resident/keys.rs"]
mod keys;
#[allow(dead_code)]
#[path = "../resident/preferences.rs"]
mod preferences;
#[allow(dead_code)]
mod power {
    include!("../resident/power.rs");
    include!("edit_power.rs");
    include!("inactive.rs");
}
#[allow(dead_code)]
mod display {
    include!("../resident/display.rs");
    include!("edit_display.rs");
}
#[path = "../resident/runtime.rs"]
mod runtime;
#[path = "../resident/watch.rs"]
mod watch;
use runtime::{WorkStatus, tray};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Power::RegisterPowerSettingNotification;
use windows_sys::core::GUID;
use winhance_power::Guid;
mod actions;
mod catalog;
mod mode;
mod model;
mod options;
mod pages;
mod place;
mod plans;
mod review;
mod rules;
mod saver;
mod software;
mod system;
mod tasks;
mod theme;
mod tweaks;
mod ui;
mod versions;
use actions::Cmd;
use model::Snapshot;
use pages::{PAGES, Page};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use theme::{Rect, Tone};
use ui::{Control, Kind};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Controls::DRAWITEMSTRUCT, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*,
        },
    },
    core::w,
};
const CLASS: *const u16 = w!("WinhanceStage23Shell");
/// Off-screen checks use a name of their own. A real start then never takes a
/// check window for the open program, and the tray never talks to one.
fn window_class() -> *const u16 {
    if offscreen() {
        w!("WinhanceCheckShell")
    } else {
        CLASS
    }
}
/// Same narrow navigation column as the original window.
const SIDE: i32 = 92;
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn scale(n: i32, dpi: i32) -> i32 {
    (n * dpi + 48).div_euclid(96)
}
fn unscale(n: i32, dpi: i32) -> i32 {
    (n * 96 + dpi / 2).div_euclid(dpi.max(1))
}

struct App {
    page: Page,
    light: bool,
    search: String,
    data: Snapshot,
    notice: Option<(Tone, String)>,
    /// The states before the change that the message tells about.
    undo: Vec<(&'static str, usize)>,
    /// What Windows is doing for this window on another thread.
    job: Option<String>,
    /// Windows already uses this plan, while its values are still being checked.
    early: Option<Guid>,
    /// Chosen part of the Privacy, Customize and Apps pages.
    tab: usize,
    filter: pages::Filter,
    show: pages::Show,
    apps: Apps,
    /// How many groups the page shows.
    groups: usize,
    /// When everything was read the last time.
    read: Instant,
    /// A change is waiting for the desktop shell to start again.
    explorer: bool,
}
impl App {
    /// The list of groups beside the search. Short pages only need it for results.
    fn jumps(&self) -> bool {
        self.groups >= JUMP_FROM && (self.page.has_commands() || !self.search.trim().is_empty())
    }
    /// Pages without a row of commands have this button beside the search.
    fn refreshes(&self) -> bool {
        !self.page.has_commands() && self.search.trim().is_empty()
    }
}
#[derive(Default)]
struct Apps {
    found: Option<software::Found>,
    /// The app that is being installed or removed.
    work: Option<&'static str>,
}
thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static MAIN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The control in use when another window came to the front.
    static FOCUS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Part of a wheel step that did not fill one unit yet.
    static WHEEL: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}
fn with<T>(run: impl FnOnce(&mut App) -> T) -> T {
    APP.with_borrow_mut(|app| run(app.as_mut().expect("window state")))
}
fn ready() -> bool {
    APP.with_borrow(Option::is_some)
}
fn main_window() -> HWND {
    MAIN.get() as HWND
}
fn offscreen() -> bool {
    std::env::args_os().any(|a| a == "--offscreen-test")
}
/// Capture options for off-screen checks, such as --page=2.
fn test_option(name: &str) -> Option<i32> {
    std::env::args()
        .find_map(|arg| arg.strip_prefix(name)?.strip_prefix('=')?.parse().ok())
        .filter(|_| offscreen())
}

/// Off-screen checks can ask for the scale of another screen, such as --dpi=144.
fn forced_dpi() -> Option<i32> {
    static FORCED: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| test_option("--dpi").filter(|dpi| (96..=384).contains(dpi)))
}
/// Scale of the screen that a window is on.
fn dpi_of(h: HWND) -> i32 {
    forced_dpi().unwrap_or_else(|| unsafe { GetDpiForWindow(h) } as i32)
}

/// Width and height of the client area in 96 dpi units.
fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(h, &mut r);
        let dpi = dpi_of(h);
        (unscale(r.right, dpi), unscale(r.bottom, dpi))
    }
}
/// Where the cards start.
fn surface_top() -> i32 {
    if with(|app| app.page.has_commands()) {
        122
    } else {
        84
    }
}
/// The rounded surface that holds the cards.
fn panel(h: HWND) -> Rect {
    let (width, height) = client(h);
    let top = surface_top();
    // The message goes below the cards, so nothing moves under the pointer.
    let notice = if with(|app| app.notice.is_some()) {
        ui::NOTICE
    } else {
        0
    };
    Rect::new(SIDE, top, width - SIDE - 12, height - top - 12 - notice)
}

/// The groups of the navigation, each with its first page.
const GROUPS: [(&str, Page); 3] = [
    ("ENERGIA", Page::Plans),
    ("TECLADO", Page::Keys),
    ("WINDOWS", Page::Privacy),
];
const GROUP_TITLE: i32 = 18;
/// Room above a title, so that it reads as the start of its own group.
const GROUP_SPACE: i32 = 10;
/// Room for the line that stands for a title in a low window.
const GROUP_GAP: i32 = 9;
/// Where everything of the navigation goes, for a window of this height.
struct Nav {
    /// Top of each page, in the order of PAGES.
    tops: [i32; 11],
    /// Top of the last entry, "Mais".
    more: i32,
    tall: i32,
    /// Group titles. A low window has no room for them and gets lines only.
    titles: Vec<(&'static str, Rect)>,
    /// Thin lines between the groups, by their top.
    lines: Vec<i32>,
}
fn nav(height: i32) -> Nav {
    let titled = (height - 146 - 3 * GROUP_TITLE - 2 * GROUP_SPACE) / 10;
    let with_titles = titled >= 46;
    // Short windows bring the entries closer together.
    let step = if with_titles {
        titled.min(62)
    } else {
        ((height - 146 - 2 * GROUP_GAP) / 10).clamp(40, 62)
    };
    let tall = step.min(54);
    let more = height - 14 - tall;
    let settings = more - 8 - tall;
    let mut found = Nav {
        tops: [settings; 11],
        more,
        tall,
        titles: Vec::new(),
        lines: Vec::new(),
    };
    let mut y = 12;
    for page in PAGES.into_iter().filter(|page| *page != Page::Settings) {
        if let Some(group) = GROUPS.iter().position(|(_, first)| *first == page) {
            if with_titles {
                y += if group > 0 { GROUP_SPACE } else { 0 };
                let title = Rect::new(8, y, 76, GROUP_TITLE - 2);
                found.titles.push((GROUPS[group].0, title));
                y += GROUP_TITLE;
            } else if group > 0 {
                found.lines.push(y + GROUP_GAP / 2);
                y += GROUP_GAP;
            }
        }
        found.tops[page.index()] = y;
        y += step;
    }
    // A line sets the two entries at the bottom apart, where there is room for it.
    let above = y - step + tall;
    if settings - above >= 10 {
        found.lines.push((above + settings) / 2);
    }
    found
}
/// Coming back to the window after this time reads everything again.
const STALE: Duration = Duration::from_secs(10);
const BATTERY_LEVEL: GUID = GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1);
/// From this many groups on, a page offers a list to jump to one of them.
const JUMP_FROM: usize = 4;
const JUMP: i32 = 116;
/// Narrower windows show the list as an icon.
const JUMP_WORDS: i32 = 960;
fn tools(h: HWND) -> Vec<(Control, Rect)> {
    let (width, height) = client(h);
    let mut list = Vec::new();
    let nav = nav(height);
    let tall = nav.tall;
    with(|app| {
        for page in PAGES {
            let control = Control::new(
                Kind::Nav {
                    glyph: page.glyph(),
                    section: page.index(),
                    on: page == app.page,
                },
                page.name(),
                76,
                Cmd::Go(page),
            );
            list.push((control, Rect::new(8, nav.tops[page.index()], 76, tall)));
        }
        let more = Kind::Nav {
            glyph: "\u{E712}",
            section: Page::Settings.index(),
            on: false,
        };
        list.push((
            Control::new(more, "Mais", 76, Cmd::More),
            Rect::new(8, nav.more, 76, tall),
        ));
        let mut x = SIDE;
        if app.page.per_plan() {
            let active = app.data.active == app.data.editing;
            let name = app
                .data
                .editing
                .and_then(|id| app.data.plan(id))
                .map_or("Sem plano".into(), |plan| plan.name.clone());
            let state = if active { " (ativo)" } else { "" };
            let text = format!("Plano: {name}{state}");
            list.push((
                Control::combo(text, 300, Cmd::PickPlan),
                Rect::new(x, 80, 300, 32),
            ));
            x += 308;
            if let Some(plan) = app.data.editing.filter(|_| !active) {
                let button = Control::button("Ativar", "", Cmd::Activate(plan))
                    .primary()
                    .named(format!("Ativar {name}"));
                let area = Rect::new(x, 80, button.width, 32);
                list.push((button, area));
            }
        }
        for (index, name) in app.page.tabs().iter().enumerate() {
            let mut tab = Control::button(name, "", Cmd::Tab(index));
            if index == app.tab && app.search.is_empty() {
                tab = tab.primary().named(format!("{name}, secção aberta"));
            }
            let area = Rect::new(x, 80, tab.width, 32);
            x += tab.width + 6;
            list.push((tab, area));
        }
        {
            let jumps = app.jumps();
            // In a narrow window the icon takes its space from the field, not from the title.
            let short = (jumps || app.refreshes()) && width < JUMP_WORDS;
            let field = if short { 200 } else { 240 };
            let find = Control::new(Kind::Search, "Pesquisar no Winhance", field, Cmd::Search);
            list.push((find, Rect::new(width - 12 - field, 24, field, 32)));
            if jumps {
                let control = if width >= JUMP_WORDS {
                    Control::combo("Ir para…", JUMP, Cmd::Jump)
                        .named("Ir para um grupo desta página")
                } else {
                    let name = "Ir para um grupo desta página";
                    Control::icon("\u{E8FD}", Tone::Plain, name, Cmd::Jump)
                };
                let area = Rect::new(width - 20 - field - control.width, 24, control.width, 32);
                list.push((control, area));
            }
        }
        if app.page == Page::Apps {
            let text = app.filter.name();
            let show = Control::combo(text, 146, Cmd::PickFilter)
                .named(format!("Mostrar aplicações: {text}"));
            list.push((show, Rect::new(width - 158, 80, 146, 32)));
        }
        // What is on the right of the tabs ends here.
        let mut edge = width - 12;
        if app.page.option_page() {
            let text = app.show.name();
            let name = format!("Mostrar opções: {text}");
            // A narrow window has no room for the words beside the tabs.
            let control = if x + 2 + 190 <= edge {
                Control::combo(text, 190, Cmd::PickShow).named(name)
            } else {
                let tone = if app.show == pages::Show::All {
                    Tone::Plain
                } else {
                    Tone::Accent
                };
                Control::icon("\u{E71C}", tone, name, Cmd::PickShow)
            };
            edge -= control.width;
            list.push((control.clone(), Rect::new(edge, 80, control.width, 32)));
            edge -= 8;
        }
        if app.page.option_page() && app.explorer {
            let text = "Reiniciar o Explorador";
            let button = Control::button(text, "\u{E72C}", Cmd::RestartExplorer).primary();
            let button = if x + 2 + button.width > edge {
                Control::icon("\u{E72C}", Tone::Accent, text, Cmd::RestartExplorer)
            } else {
                button
            };
            let area = Rect::new(edge - button.width, 80, button.width, 32);
            list.push((button, area));
        }
        if app.page == Page::Plans {
            let button = Control::button("Criar plano", "\u{E710}", Cmd::New)
                .named("Criar um plano com os valores do plano ativo");
            let area = Rect::new(x, 80, button.width, 32);
            list.push((button, area));
        }
        if app.page.option_page() || app.page == Page::Apps {
            // These pages have their own controls on the right.
        } else if app.page.has_commands() {
            let quick = Control::combo("Ações rápidas", 146, Cmd::Quick);
            list.push((quick, Rect::new(width - 158, 80, 146, 32)));
        } else if app.refreshes() {
            let refresh = Control::icon("\u{E72C}", Tone::Plain, "Atualizar", Cmd::Refresh);
            let field = if width < JUMP_WORDS { 200 } else { 240 };
            let area = Rect::new(width - 20 - field - refresh.width, 24, refresh.width, 32);
            list.push((refresh, area));
        }
        if app.notice.is_some() {
            let close = Control::icon("\u{E711}", Tone::Plain, "Fechar aviso", Cmd::CloseNotice);
            list.push((close, Rect::new(width - 50, height - 49, 32, 32)));
            if !app.undo.is_empty() {
                let undo = undo_button();
                let area = Rect::new(width - 56 - undo.width, height - 49, undo.width, 32);
                list.push((undo, area));
            }
        }
    });
    for (control, _) in &mut list {
        control.back = match with(|app| app.notice.as_ref().map(|n| n.0)) {
            Some(tone) if matches!(control.cmd, Cmd::CloseNotice | Cmd::Undo) => {
                ui::Back::Notice(tone)
            }
            _ => ui::Back::Window,
        };
    }
    list
}

fn undo_button() -> Control {
    Control::button("Anular", "\u{E7A7}", Cmd::Undo).named("Anular a última mudança")
}

/// Places everything again after a change of page, size or data.
fn refresh_window(h: HWND, keep_scroll: bool) {
    // The app lists are only read for the page that shows them.
    let first = with(|app| {
        let first = app.page == Page::Apps && app.apps.found.is_none();
        if first {
            app.apps.found = Some(software::Found::default());
        }
        first
    });
    if first {
        software::scan(h, true);
    }
    let (items, title) = with(|app| {
        let items = pages::build(app);
        let group = |item: &&ui::Item| matches!(item, ui::Item::Group(_));
        app.groups = items.iter().filter(group).count();
        (items, format!("Winhance · {}", app.page.title()))
    });
    unsafe {
        SetWindowTextW(h, wide(&title).as_ptr());
        ui::set_tools(h, tools(h));
        place_page(h);
        ui::set_page(items, keep_scroll);
        InvalidateRect(h, null(), 0);
    }
}
fn place_page(h: HWND) {
    let dpi = dpi_of(h);
    // The inset keeps the rounded corners of the surface visible.
    let r = panel(h);
    let edge = |n: i32| scale(n, dpi);
    ui::place_view(edge(r.x + 4), edge(r.y + 4), edge(r.w - 8), edge(r.h - 8));
}
fn retheme(h: HWND) {
    theme::apply(h, with(|app| app.light));
    ui::retheme();
    unsafe {
        RedrawWindow(
            h,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
}

fn paint(h: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let dpi = dpi_of(h);
        let (width, height) = client(h);
        let surface = panel(h);
        let top = height - 54;
        let p = theme::palette();
        with(|app| {
            theme::buffered(dc, ps.rcPaint, dpi, |c| {
                c.fill(Rect::new(-10, -10, 9000, 9000), p.window);
                let line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
                let index = app.page.index();
                c.icon(
                    app.page.glyph(),
                    Rect::new(SIDE + 4, 14, 48, 52),
                    40,
                    p.sections[index],
                );
                let jump = if app.jumps() && width >= JUMP_WORDS {
                    JUMP + 8
                } else if app.refreshes() && width >= JUMP_WORDS {
                    40
                } else {
                    0
                };
                let room = jump + 270;
                let text = Rect::new(SIDE + 66, 10, width - SIDE - 66 - room, 38);
                // A long title in a narrow window is drawn smaller, never cut.
                let title = app.page.title();
                let fits = theme::measure(title, 28, true, 4000, dpi).0 <= text.w;
                c.text(title, text, if fits { 28 } else { 23 }, p.ink, true, line);
                let mut note = app.page.subtitle().to_owned();
                if !app.data.source.is_empty() && app.page == Page::Plans {
                    note = format!("{} · {}", app.data.source, note);
                }
                // Missing files load as an empty object. Only a read error falls back to null.
                if app.data.prefs.data.is_null() {
                    note = "Não foi possível ler as preferências nem a cópia de segurança.".into();
                } else if app.data.prefs.using_backup() {
                    note = "A usar a cópia de segurança das preferências".into();
                }
                c.text(
                    &note,
                    Rect {
                        y: 47,
                        h: 20,
                        ..text
                    },
                    13,
                    p.faint,
                    false,
                    line,
                );
                if let Some((tone, message)) = &app.notice {
                    let (ink, back) = p.tone(*tone);
                    c.round(
                        Rect::new(surface.x, top, surface.w, 42),
                        6,
                        back,
                        Some(p.card_line),
                    );
                    let glyph = match tone {
                        Tone::Good => "\u{E73E}",
                        Tone::Accent => "\u{E895}",
                        _ => "\u{E783}",
                    };
                    c.icon(glyph, Rect::new(surface.x + 12, top, 24, 42), 16, ink);
                    let undo = if app.undo.is_empty() {
                        0
                    } else {
                        undo_button().width + 10
                    };
                    let room = Rect::new(surface.x + 46, top, surface.w - 100 - undo, 42);
                    if theme::measure(message, 14, false, 4000, dpi).0 <= room.w {
                        c.text(message, room, 14, p.ink, false, line);
                    } else {
                        // A long message takes two smaller lines instead of losing its end.
                        let lines = Rect::new(room.x, top + 4, room.w, 34);
                        let wrap = DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS;
                        c.text(message, lines, 12, p.ink, false, wrap);
                    }
                }
                c.round(surface, 8, p.panel, None);
                let nav = nav(height);
                for (title, area) in &nav.titles {
                    let middle = DT_CENTER | DT_SINGLELINE | DT_BOTTOM;
                    c.text(title, *area, 10, p.faint, true, middle);
                }
                for top in &nav.lines {
                    c.fill(Rect::new(22, *top, 48, 1), p.control_line);
                }
                ui::paint_tools(c);
            });
        });
        EndPaint(h, &ps);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_CREATE => {
                MAIN.set(h as usize);
                // The rest about the mode follows with the first reports of Windows.
                let mode = mode::chosen(model::charger());
                let mut data = Snapshot::capture_now(None, None, mode);
                // Off-screen checks can ask to see a plan that Windows changed.
                if test_option("--drift").is_some()
                    && let Some(plan) = data.plans.last_mut()
                {
                    let values = "o Windows tem 5% e o valor guardado é 0% (corrente e bateria)";
                    plan.drift = [
                        "Estado mínimo do processador",
                        "Mínimo de núcleos de estacionamento de CPU",
                    ]
                    .map(|title| format!("{title}: {values}"))
                    .into();
                }
                let light = match test_option("--light") {
                    Some(n) => n == 1,
                    None => data.prefs.data["Theme"]
                        .as_str()
                        .is_some_and(|theme| theme.contains("Light")),
                };
                let page = test_option("--page").and_then(|n| PAGES.get(n as usize).copied());
                APP.set(Some(App {
                    page: page.unwrap_or(Page::Plans),
                    light,
                    search: String::new(),
                    data,
                    notice: None,
                    undo: Vec::new(),
                    job: None,
                    early: None,
                    tab: test_option("--tab").unwrap_or(0) as usize,
                    filter: pages::Filter::All,
                    groups: 0,
                    read: Instant::now(),
                    show: match test_option("--show") {
                        Some(1) => pages::Show::Advice,
                        Some(2) => pages::Show::Changed,
                        _ => pages::Show::All,
                    },
                    apps: Apps::default(),
                    explorer: false,
                }));
                theme::apply(h, light);
                if !ui::create_page(h) {
                    return -1;
                }
                ui::retheme();
                // The charger is announced to every window, the percentage is not.
                RegisterPowerSettingNotification(
                    h as _,
                    &BATTERY_LEVEL,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                );
                mode::watch(h);
                0
            }
            WM_APP..=0xBFFF if msg == WM_APP + 20 => {
                actions::drain(h);
                0
            }
            // The tray reports finished work on another thread's behalf.
            _ if msg == WM_APP + 14 || msg == WM_APP + 15 => {
                actions::post(Cmd::Sync(true), null_mut());
                0
            }
            _ if msg == WM_APP + 17 => {
                actions::post(Cmd::Sync(false), null_mut());
                0
            }
            // A function key was pressed. Only its own page tells that.
            _ if msg == WM_APP + 19 => {
                if ready() && with(|app| app.page == Page::Keys) {
                    actions::post(Cmd::KeySeen, null_mut());
                }
                0
            }
            WM_TIMER if wp == actions::PRESSED_TIMER => {
                KillTimer(h, wp);
                actions::drain(h);
                0
            }
            _ if msg == WM_APP + 24 => {
                actions::post(Cmd::PlanSeen(wp), null_mut());
                0
            }
            _ if msg == WM_APP + 23 => {
                actions::post(Cmd::Fresh, null_mut());
                0
            }
            _ if msg == WM_APP + 22 => {
                actions::post(Cmd::JobDone, null_mut());
                0
            }
            WM_POWERBROADCAST => {
                if wp == PBT_POWERSETTINGCHANGE as usize && mode::seen(lp) {
                    actions::post(Cmd::ModeSeen, null_mut());
                }
                if ready() {
                    let source = model::power_source();
                    let new = with(|app| {
                        let new = app.data.source != source;
                        app.data.source = source;
                        new && app.page == Page::Plans
                    });
                    if new {
                        InvalidateRect(h, null(), 0);
                    }
                }
                1
            }
            versions::MESSAGE => {
                actions::post(Cmd::VersionsSeen, null_mut());
                0
            }
            software::MESSAGE => {
                actions::post(Cmd::AppNews, null_mut());
                0
            }
            WM_ACTIVATE if wp & 0xffff == 0 => {
                let focus = GetFocus();
                if IsChild(h, focus) != 0 {
                    FOCUS.set(focus as usize);
                }
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_SETFOCUS => {
                // Coming back from another window continues in the same control.
                let last = FOCUS.replace(0) as HWND;
                if !last.is_null() && IsChild(h, last) != 0 {
                    ui::focus_still(last);
                }
                0
            }
            WM_LBUTTONDOWN => {
                SetFocus(h);
                0
            }
            WM_ACTIVATE if ready() && with(|app| app.job.is_none()) => {
                // The icon announces every change of plan. Without it, this looks itself.
                let alone = FindWindowW(w!("WinhanceRustResidentV1"), null()).is_null();
                let other = || {
                    let current = winhance_power::active_scheme().ok();
                    with(|app| app.data.active) != current
                };
                if alone && other() {
                    actions::post(Cmd::Sync(true), null_mut());
                } else if with(|app| app.read.elapsed()) > STALE {
                    // Something may have changed in Windows meanwhile.
                    actions::post(Cmd::Sync(false), null_mut());
                }
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_DISPLAYCHANGE => {
                actions::post(Cmd::Sync(true), null_mut());
                0
            }
            WM_CLOSE => {
                // Leaving a field saves it. Stay open if that fails, but not
                // because of a message that was already there.
                let before = actions::failures();
                SetFocus(h);
                actions::drain(h);
                actions::finish(h);
                if actions::failures() != before {
                    return 0;
                }
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_COMMAND => {
                ui::command(wp, lp as HWND);
                0
            }
            WM_CTLCOLOREDIT => ui::edit_color(wp as HDC),
            WM_NOTIFY if ui::tip(lp) => 0,
            WM_DRAWITEM if lp != 0 => {
                ui::paint_control(&*(lp as *const DRAWITEMSTRUCT));
                1
            }
            WM_PAINT if ready() => {
                paint(h);
                0
            }
            WM_ERASEBKGND => 1,
            WM_SIZE if wp != SIZE_MINIMIZED as usize && ready() => {
                refresh_window(h, true);
                0
            }
            WM_GETMINMAXINFO => {
                let dpi = dpi_of(h);
                // A small or strongly scaled screen is lower than the usual least height.
                // The window must still fit on it, or its lower part could not be reached.
                let (x, y) = place::least_size(h, (scale(760, dpi), scale(640, dpi)));
                (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y };
                0
            }
            WM_DPICHANGED => {
                let r = *(lp as *const RECT);
                theme::clear_fonts();
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                refresh_window(h, true);
                0
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE if ready() => {
                retheme(h);
                0
            }
            WM_DESTROY => {
                place::save(h);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
/// Shortcuts that work anywhere in the window.
fn shortcut(h: HWND, msg: &MSG) -> bool {
    unsafe {
        if msg.message == WM_MOUSEWHEEL {
            // The wheel always scrolls the page, whatever has the focus.
            // Touchpads send many small steps, so the rest is kept.
            let steps = WHEEL.get() + (msg.wParam >> 16) as i16 as i32 * 96;
            WHEEL.set(steps % 120);
            ui::scroll_by(-steps / 120);
            return true;
        }
        if msg.message != WM_KEYDOWN {
            return false;
        }
        let key = msg.wParam as u16;
        let focus = GetFocus();
        if ui::key(focus, msg.wParam) {
            return true;
        }
        let control = GetKeyState(VK_CONTROL as i32) < 0;
        match key {
            VK_F5 => {
                SetFocus(h);
                actions::post(Cmd::Refresh, null_mut());
            }
            VK_NEXT => ui::scroll_by(ui::page_height() - 48),
            VK_PRIOR => ui::scroll_by(48 - ui::page_height()),
            VK_TAB if control => {
                // Ctrl+Tab goes through the sections of a page, with Shift backwards.
                let (count, now) = with(|app| (app.page.tabs().len(), app.tab));
                if count == 0 {
                    return false;
                }
                let back = GetKeyState(VK_SHIFT as i32) < 0;
                let step = if back { count - 1 } else { 1 };
                actions::post(Cmd::Tab((now + step) % count), null_mut());
            }
            VK_F1 => actions::post(Cmd::Help, null_mut()),
            // Ctrl+comma, the usual key for settings. The digits end at the tenth page.
            VK_OEM_COMMA if control => {
                ui::focus_nav(Page::Settings.index());
                actions::post(Cmd::Go(Page::Settings), null_mut());
            }
            VK_HOME if control && !ui::is_field(focus) => ui::scroll_to(0),
            VK_END if control && !ui::is_field(focus) => ui::scroll_to(i32::MAX / 2),
            // Ctrl+F, as in most programs.
            0x46 if control => return ui::focus_search(),
            0x47 if control => return ui::press_tool(Cmd::Jump),
            48..=57 if control => {
                // Zero stands for the tenth page.
                let page = (key as usize + 1) % 10;
                ui::focus_nav(page);
                actions::post(Cmd::Go(PAGES[page]), null_mut());
            }
            VK_RETURN if IsChild(h, focus) != 0 => {
                // Holding the key down is still one press.
                if msg.lParam & (1 << 30) == 0 {
                    SendMessageW(focus, BM_CLICK, 0, 0);
                }
            }
            _ => return false,
        }
        true
    }
}
fn main() {
    let arg = std::env::args_os().nth(1).unwrap_or_default();
    if arg == system::ARGUMENT {
        let args: Vec<_> = std::env::args_os()
            .skip(2)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        std::process::exit(system::elevated(&args));
    }
    if arg == tweaks::ARGUMENT {
        let args: Vec<_> = std::env::args_os()
            .skip(2)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        std::process::exit(tweaks::elevated(&args));
    }
    if arg == software::ARGUMENT {
        let args: Vec<_> = std::env::args_os()
            .skip(2)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        std::process::exit(software::elevated(&args));
    }
    if arg == "--native-tray" || arg == "--native-logon" {
        if let Err(e) = runtime::run(true)
            && e.kind() != std::io::ErrorKind::AlreadyExists
        {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(&e.to_string()).as_ptr(),
                    w!("Winhance · Área de notificação"),
                    MB_ICONERROR,
                );
            }
        }
        return;
    }
    if arg.is_empty() && unsafe { FindWindowW(w!("WinhanceRustResidentV1"), null()) }.is_null() {
        if let Err(e) = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg("--native-tray").spawn())
        {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(&e.to_string()).as_ptr(),
                    w!("Winhance · Área de notificação"),
                    MB_ICONERROR,
                );
            }
        }
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Two quick clicks on the icon must not open two windows.
        let mut existing = null_mut();
        if !offscreen() {
            existing = FindWindowW(CLASS, null());
            CreateMutexW(null(), 0, w!("Local\\WinhanceShellWindow"));
            let mut tries = 0;
            let second = GetLastError() == ERROR_ALREADY_EXISTS;
            while second && existing.is_null() && tries < 50 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                existing = FindWindowW(CLASS, null());
                tries += 1;
            }
        }
        if !existing.is_null() {
            if IsIconic(existing) != 0 {
                ShowWindow(existing, SW_RESTORE);
            }
            SetForegroundWindow(existing);
            return;
        }
        let inst = GetModuleHandleW(null());
        let mut icon = LoadIconW(inst, 101usize as *const u16);
        if icon.is_null() {
            icon = LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: window_class(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let dpi = forced_dpi().unwrap_or(GetDpiForSystem() as i32);
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        let size = |name, wanted| scale(test_option(name).unwrap_or(wanted), dpi);
        let width = size("--width", 1160).min(area.right - area.left);
        let height = size("--height", 800).min(area.bottom - area.top);
        let offscreen = std::env::args().any(|a| a == "--offscreen-test");
        let (x, y) = if offscreen {
            // A check of the pointer needs the window on the screen, still without the focus.
            let at = |name, hidden| test_option(name).unwrap_or(hidden);
            (at("--x", -6000), at("--y", -4000))
        } else {
            (
                (area.right + area.left - width) / 2,
                (area.bottom + area.top - height) / 2,
            )
        };
        // The window opens where it was closed, if that screen is still there.
        let saved = place::read((
            scale(760, dpi).min(area.right - area.left),
            scale(640, dpi).min(area.bottom - area.top),
        ));
        let (x, y, width, height) = match saved {
            Some(place) if offscreen => (x, y, place.width, place.height),
            Some(place) => (place.x, place.y, place.width, place.height),
            None => (x, y, width, height),
        };
        let h = CreateWindowExW(
            0,
            window_class(),
            w!("Winhance"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
        if offscreen {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        } else if saved.is_some_and(|place| place.maximised) {
            ShowWindow(h, SW_SHOWMAXIMIZED);
        } else {
            ShowWindow(h, SW_SHOW);
        }
        refresh_window(h, true);
        if let Some(position) = test_option("--scroll") {
            ui::scroll_by(position);
        }
        UpdateWindow(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if shortcut(h, &msg) {
                continue;
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(test)]
mod nav_tests {
    use super::*;
    #[test]
    fn navigation_fits_every_window_height_and_keeps_its_groups() {
        // 546 is the lowest client area that a window can get, on 1080 lines at 175 percent.
        for height in 546..=1500 {
            let nav = nav(height);
            let settings = nav.tops[Page::Settings.index()];
            let mut last = 0;
            for page in PAGES.into_iter().filter(|page| *page != Page::Settings) {
                let top = nav.tops[page.index()];
                assert!(
                    top >= last,
                    "{height}: {page:?} starts inside the entry above"
                );
                last = top + nav.tall;
            }
            assert!(
                last <= settings,
                "{height}: the pages reach the lower entries"
            );
            assert!(settings + nav.tall <= nav.more && nav.more + nav.tall <= height);
            // A title is right above the first page of its group and below what comes before.
            assert!(matches!(nav.titles.len(), 0 | 3), "{height}");
            for ((name, title), (group, first)) in nav.titles.iter().zip(GROUPS) {
                assert_eq!(*name, group);
                let below = nav.tops[first.index()];
                assert!(title.y + title.h <= below && below - title.y <= GROUP_TITLE);
                let above = PAGES
                    .iter()
                    .map(|page| nav.tops[page.index()])
                    .filter(|top| *top < title.y)
                    .max();
                assert!(
                    above.is_none_or(|top| top + nav.tall <= title.y),
                    "{height}"
                );
            }
            // No line runs through an entry.
            for line in &nav.lines {
                for top in nav.tops.iter().chain([&nav.more]) {
                    assert!(
                        !(*top..top + nav.tall).contains(line),
                        "{height}: line {line}"
                    );
                }
            }
        }
        // The usual window names its three groups. The smallest one only separates them.
        assert_eq!(nav(768).titles.len(), 3);
        let low = nav(601);
        assert!(low.titles.is_empty() && low.lines.len() >= 2);
    }
}
