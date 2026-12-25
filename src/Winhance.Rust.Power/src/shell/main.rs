#![windows_subsystem = "windows"]
#[path = "../resident/automation.rs"]
mod automation;
mod editor;
#[path = "../resident/history.rs"]
mod history;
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
mod actions;
mod catalog;
mod model;
mod options;
mod pages;
mod plans;
mod review;
mod rules;
mod software;
mod system;
mod tasks;
mod theme;
mod tweaks;
mod ui;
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
    /// Chosen part of the Privacy, Customize and Apps pages.
    tab: usize,
    filter: pages::Filter,
    apps: Apps,
    /// A change is waiting for the desktop shell to start again.
    explorer: bool,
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

/// Width and height of the client area in 96 dpi units.
fn client(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(h, &mut r);
        let dpi = GetDpiForWindow(h) as i32;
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

fn tools(h: HWND) -> Vec<(Control, Rect)> {
    let (width, height) = client(h);
    let mut list = Vec::new();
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
            // Short windows bring the entries closer together.
            let step = ((height - 146) / 9).clamp(50, 62);
            let y = if page == Page::Settings {
                height - 130
            } else {
                12 + page.index() as i32 * step
            };
            list.push((control, Rect::new(8, y, 76, step.min(54))));
        }
        let more = Kind::Nav {
            glyph: "\u{E712}",
            section: Page::Settings.index(),
            on: false,
        };
        list.push((
            Control::new(more, "Mais", 76, Cmd::More),
            Rect::new(8, height - 68, 76, 54),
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
        if app.page.searchable() {
            let text = if app.page == Page::Apps {
                "Pesquisar aplicações"
            } else {
                "Pesquisar definições"
            };
            let find = Control::new(Kind::Search, text, 240, Cmd::Search);
            list.push((find, Rect::new(width - 252, 24, 240, 32)));
        }
        if app.page == Page::Apps {
            let text = app.filter.name();
            let show = Control::combo(text, 146, Cmd::PickFilter)
                .named(format!("Mostrar aplicações: {text}"));
            list.push((show, Rect::new(width - 158, 80, 146, 32)));
        }
        if app.page.option_page() && app.explorer {
            let text = "Reiniciar o Explorador";
            let button = Control::button(text, "\u{E72C}", Cmd::RestartExplorer).primary();
            let button = if x + button.width > width - 12 {
                Control::icon("\u{E72C}", Tone::Accent, text, Cmd::RestartExplorer)
            } else {
                button
            };
            let area = Rect::new(width - 12 - button.width, 80, button.width, 32);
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
        } else {
            let refresh = Control::button("Atualizar", "\u{E72C}", Cmd::Refresh);
            let area = Rect::new(width - 12 - refresh.width, 24, refresh.width, 32);
            list.push((refresh, area));
        }
        if app.notice.is_some() {
            let close = Control::icon("\u{E711}", Tone::Plain, "Fechar aviso", Cmd::CloseNotice);
            list.push((close, Rect::new(width - 50, height - 49, 32, 32)));
        }
    });
    for (control, _) in &mut list {
        control.back = match with(|app| app.notice.as_ref().map(|n| n.0)) {
            Some(tone) if control.cmd == Cmd::CloseNotice => ui::Back::Notice(tone),
            _ => ui::Back::Window,
        };
    }
    list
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
        (
            pages::build(app),
            format!("Winhance · {}", app.page.title()),
        )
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
    let dpi = unsafe { GetDpiForWindow(h) } as i32;
    // The inset keeps the rounded corners of the surface visible.
    let r = panel(h);
    let edge = |n: i32| scale(n, dpi);
    unsafe {
        MoveWindow(
            ui::view(),
            edge(r.x + 4),
            edge(r.y + 4),
            edge(r.w - 8),
            edge(r.h - 8),
            0,
        );
    }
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
        let dpi = GetDpiForWindow(h) as i32;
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
                let room = if app.page.searchable() { 270 } else { 150 };
                let text = Rect::new(SIDE + 66, 10, width - SIDE - 66 - room, 38);
                c.text(app.page.title(), text, 28, p.ink, true, line);
                let mut note = app.page.subtitle().to_owned();
                if !app.data.source.is_empty() && app.page == Page::Plans {
                    note = format!("{} · {}", app.data.source, note);
                }
                if app.data.prefs.using_backup() {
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
                    c.text(
                        message,
                        Rect::new(surface.x + 46, top, surface.w - 100, 42),
                        14,
                        p.ink,
                        false,
                        line,
                    );
                }
                c.round(surface, 8, p.panel, None);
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
                let data = Snapshot::capture(None, None);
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
                    tab: test_option("--tab").unwrap_or(0) as usize,
                    filter: pages::Filter::All,
                    apps: Apps::default(),
                    explorer: false,
                }));
                theme::apply(h, light);
                if !ui::create_page(h) {
                    return -1;
                }
                ui::retheme();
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
            WM_ACTIVATE if ready() => {
                let current = winhance_power::active_scheme().ok();
                if with(|app| app.data.active) != current {
                    actions::post(Cmd::Sync(true), null_mut());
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
                let dpi = GetDpiForWindow(h) as i32;
                (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: scale(760, dpi),
                    y: scale(640, dpi),
                };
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
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let dpi = GetDpiForSystem() as i32;
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        let size = |name, wanted| scale(test_option(name).unwrap_or(wanted), dpi);
        let width = size("--width", 1160).min(area.right - area.left);
        let height = size("--height", 800).min(area.bottom - area.top);
        let offscreen = std::env::args().any(|a| a == "--offscreen-test");
        let (x, y) = if offscreen {
            (-6000, -4000)
        } else {
            (
                (area.right + area.left - width) / 2,
                (area.bottom + area.top - height) / 2,
            )
        };
        let h = CreateWindowExW(
            0,
            CLASS,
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
