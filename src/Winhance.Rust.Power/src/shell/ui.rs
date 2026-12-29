//! Settings cards. Each control is a real Windows child control, so keyboard
//! navigation and screen readers work. Only the drawing is custom.
use super::*;
use crate::actions::Cmd;
use crate::runtime::flyout::{Symbol, emoji};
use crate::theme::{
    Canvas, Palette, Rect, Tone, buffered, buffered_whole, measure, palette, theme_control,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;
use windows_sys::Win32::UI::Controls::*;

const MAX_WIDTH: i32 = 1200;
const MARGIN: i32 = 24;
const PAD: i32 = 16;
const TEXT_LEFT: i32 = 56;
const GAP: i32 = 8;
pub const CONTROL: i32 = 32;
const CAPTION: i32 = 17;
const FIRST_ID: usize = 1000;
/// Height of the message at the bottom with its distance to the cards.
pub const NOTICE: i32 = 48;

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Nav {
        glyph: &'static str,
        section: usize,
        on: bool,
    },
    Combo,
    Number {
        value: u32,
        max: u32,
        unit: &'static str,
    },
    Toggle(bool),
    Button {
        glyph: &'static str,
        primary: bool,
    },
    Icon(&'static str, Tone),
    Search,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Back {
    Window,
    Card,
    Notice(Tone),
}
#[derive(Clone, Debug)]
pub struct Control {
    pub kind: Kind,
    pub text: String,
    /// What a screen reader announces.
    pub name: String,
    pub caption: &'static str,
    pub width: i32,
    pub cmd: Cmd,
    pub back: Back,
    pub enabled: bool,
    /// Picture in front of the text of a list.
    pub glyph: &'static str,
    /// What the pointer shows over it, where the text alone could be misread.
    pub hint: &'static str,
}
impl Control {
    pub fn new(kind: Kind, text: impl Into<String>, width: i32, cmd: Cmd) -> Self {
        let text = text.into();
        Self {
            kind,
            name: text.clone(),
            text,
            caption: "",
            width,
            cmd,
            back: Back::Card,
            enabled: true,
            glyph: "",
            hint: "",
        }
    }
    pub fn combo(text: impl Into<String>, width: i32, cmd: Cmd) -> Self {
        Self::new(Kind::Combo, text, width, cmd)
    }
    pub fn button(text: &str, glyph: &'static str, cmd: Cmd) -> Self {
        let icon = if glyph.is_empty() { 0 } else { 24 };
        let width = measure(text, 14, false, 600, 96).0 + 26 + icon;
        Self::new(
            Kind::Button {
                glyph,
                primary: false,
            },
            text,
            width,
            cmd,
        )
    }
    pub fn primary(mut self) -> Self {
        if let Kind::Button { primary, .. } = &mut self.kind {
            *primary = true;
        }
        self
    }
    pub fn icon(glyph: &'static str, tone: Tone, name: impl Into<String>, cmd: Cmd) -> Self {
        Self::new(Kind::Icon(glyph, tone), name, CONTROL, cmd)
    }
    pub fn toggle(on: bool, name: &str, cmd: Cmd) -> Self {
        let state = if on { "Ligado" } else { "Desligado" };
        let mut control = Self::new(Kind::Toggle(on), state, 118, cmd);
        control.name = format!("{name}: {state}");
        control
    }
    pub fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }
    /// Buttons below each other look tidy with one width.
    pub fn at_least(mut self, width: i32) -> Self {
        self.width = self.width.max(width);
        self
    }
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    pub fn glyph(mut self, glyph: &'static str) -> Self {
        self.glyph = glyph;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn caption(mut self, caption: &'static str) -> Self {
        self.caption = caption;
        self
    }
    fn edit(&self) -> bool {
        matches!(self.kind, Kind::Number { .. } | Kind::Search)
    }
    fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(&self.kind) == std::mem::discriminant(&other.kind)
    }
    /// Both can be drawn by the same Windows control.
    fn same_class(&self, other: &Self) -> bool {
        if self.edit() || other.edit() {
            self.same_kind(other)
        } else {
            true
        }
    }
    fn same_window(&self, other: &Self) -> bool {
        self.cmd == other.cmd && self.same_kind(other)
    }
    /// The same control with another state, such as a switch after a click.
    fn same_place(&self, other: &Self) -> bool {
        self.cmd.same_target(&other.cmd) && self.same_kind(other)
    }
}

#[derive(Default, Clone, Debug)]
pub struct Card {
    pub icon: &'static str,
    /// A picture in colour in place of the icon.
    pub symbol: Option<Symbol>,
    pub title: String,
    pub detail: String,
    pub pills: Vec<(Tone, &'static str)>,
    pub warning: String,
    pub controls: Vec<Control>,
}
#[derive(Clone, Debug)]
pub enum Item {
    Group(String),
    Card(Card),
    /// Keyboard keys, each with the control that belongs to it.
    Keys(Vec<(String, Control)>),
    Empty(String),
}

#[derive(Clone, Copy, Default, Debug)]
struct Block {
    area: Rect,
    /// Text column, for cards only.
    text: Rect,
    detail: i32,
}
struct Placed {
    control: Control,
    /// Scale that the font of a text field was set for.
    dpi: i32,
    hwnd: HWND,
    label: HWND,
    area: Rect,
}
#[derive(Default)]
struct View {
    hwnd: usize,
    items: Vec<Item>,
    blocks: Vec<Block>,
    placed: Vec<Placed>,
    scroll: i32,
    height: i32,
    /// Where the pointer holds the scroll thumb, from its top.
    drag: Option<i32>,
    /// The pointer is over the scroll strip.
    hot: bool,
}
thread_local! {
    static VIEW: RefCell<View> = RefCell::new(View::default());
    static TOOLS: RefCell<Vec<Placed>> = const { RefCell::new(Vec::new()) };
    static CONTROLS: RefCell<HashMap<usize, Control>> = RefCell::new(HashMap::new());
    static HOVER: Cell<usize> = const { Cell::new(0) };
}

const KEY_CAP: i32 = 60;
const KEY_ROW: i32 = 40;
/// Where each key goes, in two columns when there is room for them.
fn key_cells(area: Rect, count: usize) -> Vec<Rect> {
    let columns = if area.w >= 620 { 2 } else { 1 };
    let between = 24;
    let width = (area.w - 2 * PAD - (columns - 1) * between) / columns;
    let cell = |index: i32| {
        let (row, column) = (index / columns, index % columns);
        let x = area.x + PAD + column * (width + between);
        Rect::new(x, area.y + PAD + row * (KEY_ROW + 10), width, KEY_ROW)
    };
    (0..count as i32).map(cell).collect()
}

/// Positions in 96 dpi units, from the top of the page.
fn arrange(items: &[Item], width: i32, dpi: i32) -> (Vec<Block>, Vec<(Control, Rect)>, i32) {
    let inner = (width - 2 * MARGIN).clamp(200, MAX_WIDTH);
    // Wide windows keep the cards under the title instead of in the middle.
    let x = MARGIN.min((width - inner) / 2).max(0);
    let mut y = 16;
    let mut blocks = Vec::new();
    let mut controls = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let mut block = Block::default();
        match item {
            Item::Group(_) => {
                y += if index == 0 { 0 } else { 20 };
                block.area = Rect::new(x, y, inner, 22);
                y += 30;
            }
            Item::Empty(text) => {
                let height = measure(text, 14, false, inner - 40, dpi).1 + 48;
                block.area = Rect::new(x, y, inner, height);
                y += height + 4;
            }
            Item::Keys(keys) => {
                let cells = key_cells(Rect::new(x, y, inner, 0), keys.len());
                let end = cells.last().map_or(y, |cell| cell.y + cell.h) + PAD;
                block.area = Rect::new(x, y, inner, end - y);
                for ((_, control), cell) in keys.iter().zip(cells) {
                    let left = KEY_CAP + 10;
                    let area = Rect::new(cell.x + left, cell.y, cell.w - left, cell.h);
                    controls.push((control.clone(), area));
                }
                y = end + 4;
            }
            Item::Card(card) => {
                let spacing = |a: &Control| {
                    if matches!(a.kind, Kind::Icon(..)) {
                        2
                    } else {
                        GAP
                    }
                };
                let mut widths: Vec<i32> = card.controls.iter().map(|c| c.width).collect();
                let gaps: i32 = card.controls.iter().rev().skip(1).map(spacing).sum();
                let total = widths.iter().sum::<i32>() + gaps;
                let left = if card.icon.is_empty() { PAD } else { TEXT_LEFT };
                let beside = inner - left - PAD - total - if total > 0 { PAD } else { 0 };
                // Narrow windows move the controls below the text.
                let below = total > 0 && beside < 250;
                // Wide lists give up some width there, so that all stay inside the card.
                let over = total - (inner - left - PAD);
                let lists = |c: &Control| matches!(c.kind, Kind::Combo | Kind::Number { .. });
                let count = card.controls.iter().filter(|c| lists(c)).count() as i32;
                if below && over > 0 && count > 0 {
                    for (width, control) in widths.iter_mut().zip(&card.controls) {
                        if lists(control) {
                            *width = (*width - (over + count - 1) / count).max(120);
                        }
                    }
                }
                let text_width = if below { inner - left - PAD } else { beside };
                let detail = if card.detail.is_empty() {
                    0
                } else {
                    measure(&card.detail, 12, false, text_width, dpi).1
                };
                let mut text = 20 + detail;
                if !card.warning.is_empty() {
                    text += 2 + measure(&card.warning, 12, false, text_width, dpi).1;
                }
                if !card.pills.is_empty() {
                    text += 24;
                }
                let captions = card.controls.iter().any(|c| !c.caption.is_empty());
                let strip = if card.controls.is_empty() {
                    0
                } else {
                    CONTROL + if captions { CAPTION } else { 0 }
                };
                let height = if below {
                    12 + text + 10 + strip + 14
                } else {
                    (text + 26).max(strip + 24).max(62)
                };
                block.area = Rect::new(x, y, inner, height);
                let text_top = if below {
                    y + 12
                } else {
                    y + (height - text) / 2
                };
                block.text = Rect::new(x + left, text_top, text_width, text);
                block.detail = detail;
                let mut cx = if below {
                    x + left
                } else {
                    x + inner - PAD - total
                };
                let cy = if below {
                    text_top + text + 10
                } else {
                    y + (height - strip) / 2
                } + strip
                    - CONTROL;
                for (control, width) in card.controls.iter().zip(widths) {
                    let area = Rect::new(cx, cy, width.min(inner - 2 * PAD), CONTROL);
                    cx += width + spacing(control);
                    controls.push((control.clone(), area));
                }
                y += height + 4;
            }
        }
        blocks.push(block);
    }
    (blocks, controls, y + 20)
}

unsafe extern "system" fn watch<const EDIT: bool>(
    h: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    unsafe {
        match msg {
            WM_MOUSEMOVE if HOVER.get() != h as usize => {
                let old = HOVER.replace(h as usize) as HWND;
                InvalidateRect(old, null(), 0);
                InvalidateRect(h, null(), 0);
                TrackMouseEvent(&mut TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                });
            }
            WM_MOUSELEAVE => {
                HOVER.set(0);
                InvalidateRect(h, null(), 0);
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                if EDIT {
                    frame_changed(h);
                }
                // Scrolling under a pressed button would lose the click.
                if msg == WM_SETFOCUS && !STILL.get() {
                    reveal(h);
                }
            }
            _ => {}
        }
        // The hint window hears of the pointer here. Letting it listen to every
        // message of every button made resizing the window cost half as much again.
        let tip = TIP.get() as HWND;
        if !EDIT && !tip.is_null() && matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP) {
            let relay = MSG {
                hwnd: h,
                message: msg,
                wParam: wp,
                lParam: lp,
                ..Default::default()
            };
            SendMessageW(tip, TTM_RELAYEVENT, 0, &relay as *const _ as isize);
        }
        let pressed = matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK);
        let still = STILL.get();
        if pressed {
            STILL.set(true);
        }
        let original = if EDIT {
            EDIT_PROC.get()
        } else {
            BUTTON_PROC.get()
        };
        let result = match original {
            Some(&proc) => CallWindowProcW(std::mem::transmute(proc), h, msg, wp, lp),
            None => DefWindowProcW(h, msg, wp, lp),
        };
        if pressed {
            STILL.set(still);
        }
        if EDIT && msg == WM_PAINT && GetWindowTextLengthW(h) == 0 {
            hint(h);
        }
        result
    }
}
thread_local! {
    /// Set while the focus moves without the keyboard, so the page stays put.
    static STILL: Cell<bool> = const { Cell::new(false) };
    /// Set while the window itself empties the search box.
    static CLEARING: Cell<bool> = const { Cell::new(false) };
}
/// Gives the focus to a control without scrolling to it.
pub fn focus_still(h: HWND) {
    let before = STILL.replace(true);
    unsafe { SetFocus(h) };
    STILL.set(before);
}
thread_local! {
    static TIP: Cell<usize> = const { Cell::new(0) };
    static TIP_TEXT: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}
/// One hint window for all controls. It asks for the words when it needs them.
fn tip_window() -> HWND {
    let known = TIP.get() as HWND;
    if !known.is_null() {
        return known;
    }
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            null(),
            WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
            0,
            0,
            0,
            0,
            main_window(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let dpi = dpi_of(main_window());
        SendMessageW(h, TTM_SETMAXTIPWIDTH, 0, scale(380, dpi) as isize);
        theme_control(h);
        TIP.set(h as usize);
        h
    }
}
fn tip_tool(parent: HWND, control: HWND) -> TTTOOLINFOW {
    TTTOOLINFOW {
        cbSize: size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_IDISHWND,
        hwnd: parent,
        uId: control as usize,
        // This value asks the parent for the words each time.
        lpszText: usize::MAX as *mut u16,
        ..Default::default()
    }
}
/// What a picture button does, or the text of a list or button that did not fit.
fn tip_words(control: &Control, h: HWND) -> Option<String> {
    let width = unsafe {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        unscale(r.right, dpi_of(h))
    };
    if !control.hint.is_empty() {
        return Some(control.hint.to_owned());
    }
    let room = match control.kind {
        Kind::Icon(..) => return Some(control.name.clone()),
        Kind::Combo if control.glyph.is_empty() => width - 38,
        Kind::Combo => width - 67,
        Kind::Button { glyph: "", .. } => width - 8,
        Kind::Button { .. } => width - 43,
        _ => return None,
    };
    (measure(&control.text, 14, false, 4000, 96).0 > room).then(|| control.text.clone())
}
/// Answers the hint window. False when the message was about something else.
pub fn tip(lp: isize) -> bool {
    unsafe {
        let head = &*(lp as *const NMHDR);
        if head.code != TTN_GETDISPINFOW {
            return false;
        }
        let h = head.idFrom as HWND;
        let words = control_of(h).and_then(|control| tip_words(&control, h));
        TIP_TEXT.with_borrow_mut(|text| {
            *text = wide(&words.unwrap_or_default());
            (*(lp as *mut NMTTDISPINFOW)).lpszText = text.as_mut_ptr();
        });
        true
    }
}
static EDIT_PROC: OnceLock<isize> = OnceLock::new();
static BUTTON_PROC: OnceLock<isize> = OnceLock::new();

/// Draws the search hint with readable contrast. The system one is too dim.
fn hint(h: HWND) {
    let Some(control) = control_of(h).filter(|c| c.kind == Kind::Search) else {
        return;
    };
    unsafe {
        let dpi = dpi_of(h);
        let dc = GetDC(h);
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        r.left += 1;
        let old = SelectObject(dc, theme::font(scale(14, dpi), false, false));
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, theme::colorref(palette().soft));
        DrawTextW(dc, wide(&control.text).as_ptr(), -1, &mut r, DT_SINGLELINE);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
    }
}

/// The box around a text field belongs to its parent.
fn frame_changed(h: HWND) {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r);
        let parent = GetParent(h);
        MapWindowPoints(null_mut(), parent, (&mut r as *mut RECT).cast(), 2);
        InflateRect(&mut r, 40, 12);
        InvalidateRect(parent, &r, 0);
    }
}

fn inner_edit(area: Rect, control: &Control) -> Rect {
    match control.kind {
        Kind::Number { unit, .. } => {
            let unit = if unit.is_empty() {
                0
            } else {
                10 + 8 * unit.len() as i32
            };
            Rect::new(area.x + 11, area.y + 7, area.w - 17 - unit, 19)
        }
        _ => Rect::new(area.x + 34, area.y + 7, area.w - 44, 19),
    }
}

fn create(parent: HWND, id: usize, control: &Control) -> (HWND, HWND) {
    unsafe {
        let instance = GetModuleHandleW(null());
        let window = |class, text: &str, style, id: usize| {
            CreateWindowExW(
                0,
                class,
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                parent,
                id as HMENU,
                instance,
                null(),
            )
        };
        if !control.edit() {
            let h = window(
                w!("BUTTON"),
                &control.name,
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                id,
            );
            CONTROLS.with_borrow_mut(|c| c.insert(h as usize, control.clone()));
            let old = SetWindowLongPtrW(h, GWLP_WNDPROC, watch::<false> as *const () as isize);
            BUTTON_PROC.get_or_init(|| old);
            let tool = tip_tool(parent, h);
            SendMessageW(tip_window(), TTM_ADDTOOLW, 0, &tool as *const _ as isize);
            return (h, null_mut());
        }
        // An empty-sized label right before the field gives it its spoken name.
        let label = window(w!("STATIC"), &control.name, 0, 0);
        let number = matches!(control.kind, Kind::Number { .. });
        let style = if number { ES_NUMBER } else { ES_AUTOHSCROLL } as u32;
        let h = window(w!("EDIT"), "", style | WS_TABSTOP, id);
        CONTROLS.with_borrow_mut(|c| c.insert(h as usize, control.clone()));
        let old = SetWindowLongPtrW(h, GWLP_WNDPROC, watch::<true> as *const () as isize);
        EDIT_PROC.get_or_init(|| old);
        if let Kind::Number { max, .. } = control.kind {
            SendMessageW(h, EM_SETLIMITTEXT, max.to_string().len(), 0);
        }
        (h, label)
    }
}

fn sync(
    parent: HWND,
    placed: &'static std::thread::LocalKey<RefCell<Vec<Placed>>>,
    wanted: Vec<(Control, Rect)>,
    first: usize,
) {
    let old = placed.with_borrow_mut(std::mem::take);
    let (now, focus) = sync_controls(parent, old, wanted, first, 0);
    placed.set(now);
    if let Some(focus) = focus {
        focus_still(focus);
    }
}
/// Adds a window to a joint move, or moves it at once if Windows ran out of room.
unsafe fn place(moves: HDWP, h: HWND, above: HWND, r: [i32; 4], flags: u32) -> HDWP {
    unsafe {
        if !moves.is_null() {
            return DeferWindowPos(moves, h, above, r[0], r[1], r[2], r[3], flags);
        }
        SetWindowPos(h, above, r[0], r[1], r[2], r[3], flags);
        null_mut()
    }
}
/// Finds the current window of each wanted control, first by its exact command.
/// What is left over is used again, because new windows are slow. The ones in
/// use never turn into another control.
fn pair_up(old: &[Placed], wanted: &[(Control, Rect)], in_use: &[HWND]) -> Vec<Option<usize>> {
    let mut used = vec![false; old.len()];
    let mut pairs = vec![None; wanted.len()];
    let tests: [fn(&Control, &Control) -> bool; 3] = [
        Control::same_window,
        Control::same_place,
        Control::same_class,
    ];
    for (pass, same) in tests.into_iter().enumerate() {
        if pass == 2 {
            for (used, p) in used.iter_mut().zip(old) {
                *used |= in_use.contains(&p.hwnd);
            }
        }
        for (index, (control, _)) in wanted.iter().enumerate() {
            if pairs[index].is_some() {
                continue;
            }
            // Most controls are still in the same position.
            let near = Some(index).filter(|i| *i < old.len());
            let found = near
                .into_iter()
                .chain(0..old.len())
                .find(|i| !used[*i] && same(&old[*i].control, control));
            if let Some(found) = found {
                used[found] = true;
                pairs[index] = Some(found);
            }
        }
    }
    pairs
}
/// Keeps the windows of the controls that stay, so a click that is under way
/// and the focus are never lost. Returns the control that should get the focus
/// when the one that had it is gone.
fn sync_controls(
    parent: HWND,
    old: Vec<Placed>,
    wanted: Vec<(Control, Rect)>,
    first: usize,
    scroll: i32,
) -> (Vec<Placed>, Option<HWND>) {
    unsafe {
        let dpi = dpi_of(parent);
        let focus = GetFocus();
        let pairs = pair_up(&old, &wanted, &[focus, GetCapture()]);
        let in_order =
            old.len() == wanted.len() && pairs.iter().enumerate().all(|(i, pair)| *pair == Some(i));
        let mut lost = None;
        for (index, p) in old.iter().enumerate() {
            if pairs.contains(&Some(index)) {
                continue;
            }
            if p.hwnd == focus {
                lost = Some(index);
            }
            if !p.control.edit() {
                let tool = tip_tool(parent, p.hwnd);
                SendMessageW(tip_window(), TTM_DELTOOLW, 0, &tool as *const _ as isize);
            }
            DestroyWindow(p.hwnd);
            CONTROLS.with_borrow_mut(|c| c.remove(&(p.hwnd as usize)));
            if !p.label.is_null() {
                DestroyWindow(p.label);
            }
        }
        let mut result: Vec<Placed> = Vec::with_capacity(wanted.len());
        // The window order is also the order of the Tab key.
        let mut above = HWND_TOP;
        let mut corner = POINT::default();
        ClientToScreen(parent, &mut corner);
        // Moving everything in one step is much faster than one by one.
        let mut moves = BeginDeferWindowPos(wanted.len() as i32 + 1);
        for (index, (control, area)) in wanted.into_iter().enumerate() {
            let (hwnd, label, before) = match pairs[index] {
                Some(found) => {
                    let p = &old[found];
                    (p.hwnd, p.label, Some(&p.control))
                }
                None => {
                    let (hwnd, label) = create(parent, first + index, &control);
                    (hwnd, label, None)
                }
            };
            if !in_order {
                SetWindowLongPtrW(hwnd, GWLP_ID, (first + index) as isize);
                if !label.is_null() {
                    let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    moves = place(moves, label, above, [0; 4], keep);
                    above = label;
                }
            }
            CONTROLS.with_borrow_mut(|c| c.insert(hwnd as usize, control.clone()));
            if let Kind::Number { value, max, .. } = control.kind {
                if before.is_some_and(|b| b.cmd != control.cmd) {
                    // The field belongs to another setting from now on.
                    SendMessageW(hwnd, EM_SETMODIFY, 0, 0);
                    SendMessageW(hwnd, EM_SETLIMITTEXT, max.to_string().len(), 0);
                }
                // Never overwrite what is being typed.
                if SendMessageW(hwnd, EM_GETMODIFY, 0, 0) == 0 {
                    SetWindowTextW(hwnd, wide(&value.to_string()).as_ptr());
                }
            }
            if before.is_some_and(|b| b.name != control.name) {
                // The spoken name of a text field is in the label before it.
                let named = if label.is_null() { hwnd } else { label };
                SetWindowTextW(named, wide(&control.name).as_ptr());
            }
            if (IsWindowEnabled(hwnd) != 0) != control.enabled {
                EnableWindow(hwnd, i32::from(control.enabled));
            }
            let r = if control.edit() {
                if pairs[index].is_none_or(|found| old[found].dpi != dpi) {
                    SendMessageW(
                        hwnd,
                        WM_SETFONT,
                        theme::font(scale(14, dpi), false, false) as usize,
                        0,
                    );
                    // Setting a font adds margins, which would break the column.
                    SendMessageW(
                        hwnd,
                        EM_SETMARGINS,
                        (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                        0,
                    );
                }
                inner_edit(area, &control)
            } else {
                area
            };
            let (x, y) = (scale(r.x, dpi), scale(r.y, dpi) - scroll);
            let size = (
                scale(r.x + r.w, dpi) - scale(r.x, dpi),
                scale(r.y + r.h, dpi) - scale(r.y, dpi),
            );
            let mut now = RECT::default();
            GetWindowRect(hwnd, &mut now);
            let still = (now.left - corner.x, now.top - corner.y) == (x, y)
                && (now.right - now.left, now.bottom - now.top) == size;
            if !(still && in_order) {
                let mut flags = SWP_NOACTIVATE | SWP_NOCOPYBITS;
                if in_order {
                    flags |= SWP_NOZORDER;
                }
                moves = place(moves, hwnd, above, [x, y, size.0, size.1], flags);
            }
            above = hwnd;
            InvalidateRect(hwnd, null(), 0);
            result.push(Placed {
                control,
                dpi,
                hwnd,
                label,
                area,
            });
        }
        if !moves.is_null() {
            EndDeferWindowPos(moves);
        }
        let next = lost.and_then(|index| {
            let last = result.len().checked_sub(1)?;
            Some(result[index.min(last)].hwnd)
        });
        (result, next)
    }
}

pub fn control_of(h: HWND) -> Option<Control> {
    CONTROLS.with_borrow(|c| c.get(&(h as usize)).cloned())
}

/// Controls outside the scrolling page: navigation, search and commands.
pub fn set_tools(main: HWND, wanted: Vec<(Control, Rect)>) {
    sync(main, &TOOLS, wanted, 1);
}
/// Empties the search box. The page is built again by the caller.
pub fn clear_search() {
    let find = |p: &Placed| (p.control.kind == Kind::Search).then_some(p.hwnd);
    if let Some(h) = TOOLS.with_borrow(|t| t.iter().find_map(find)) {
        CLEARING.set(true);
        unsafe { SetWindowTextW(h, w!("")) };
        CLEARING.set(false);
    }
}
/// Ctrl+F. False on pages without a search box.
pub fn focus_search() -> bool {
    let find = |p: &Placed| (p.control.kind == Kind::Search).then_some(p.hwnd);
    let Some(h) = TOOLS.with_borrow(|t| t.iter().find_map(find)) else {
        return false;
    };
    unsafe {
        SetFocus(h);
        SendMessageW(h, EM_SETSEL, 0, -1);
    }
    true
}
/// A text or number field, where Home and End move inside the text.
pub fn is_field(h: HWND) -> bool {
    control_of(h).is_some_and(|control| control.edit())
}
pub fn focus_nav(index: usize) {
    if let Some(h) = TOOLS.with_borrow(|t| t.get(index).map(|p| p.hwnd)) {
        unsafe { SetFocus(h) };
    }
}
pub fn paint_tools(c: &Canvas) {
    TOOLS.with_borrow(|tools| {
        for p in tools {
            paint_field(c, p, p.area);
        }
    });
}

pub fn view() -> HWND {
    VIEW.with_borrow(|v| v.hwnd as HWND)
}
pub fn set_page(items: Vec<Item>, keep_scroll: bool) {
    VIEW.with_borrow_mut(|v| {
        v.items = items;
        if !keep_scroll {
            v.scroll = 0;
        }
    });
    layout();
}
pub fn layout() {
    let h = view();
    if h.is_null() {
        return;
    }
    unsafe {
        let dpi = dpi_of(h);
        let mut client = RECT::default();
        GetClientRect(h, &mut client);
        let items = VIEW.with_borrow(|v| v.items.clone());
        // The scroll bar always has its space, so the page never moves sideways.
        let width = shown_width(h);
        let (blocks, controls, height) = arrange(&items, unscale(width, dpi), dpi);
        let (old, scroll) = VIEW.with_borrow_mut(|v| {
            v.blocks = blocks;
            v.height = scale(height, dpi);
            // The message at the bottom takes and returns this space. Near the
            // end of the page the cards must not move because of it.
            let spare = scale(NOTICE, dpi);
            let end = (v.height + spare - client.bottom).max(0);
            v.scroll = v.scroll.clamp(0, end);
            (std::mem::take(&mut v.placed), v.scroll)
        });
        SendMessageW(h, WM_SETREDRAW, 0, 0);
        let (placed, focus) = sync_controls(h, old, controls, FIRST_ID, scroll);
        SendMessageW(h, WM_SETREDRAW, 1, 0);
        VIEW.with_borrow_mut(|v| v.placed = placed);
        if let Some(focus) = focus {
            focus_still(focus);
        }
        bar(h, client.bottom);
        RedrawWindow(
            h,
            null(),
            null_mut(),
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_FRAME,
        );
    }
}
/// The page draws its own slim scroll thumb, so no dark track cuts through the
/// rounded surface. The scroll bar of Windows stays outside the visible part,
/// where other programs still find the position.
#[derive(Clone, Copy)]
struct Thumb {
    /// The part of the page that reacts to the pointer.
    strip: RECT,
    track: (i32, i32),
    top: i32,
    size: i32,
    /// The furthest scroll position.
    reach: i32,
}
fn shown_width(h: HWND) -> i32 {
    unsafe {
        let mut frame = RECT::default();
        GetWindowRect(h, &mut frame);
        // The scroll bar of Windows always has the size of the real screen.
        frame.right - frame.left - GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(h))
    }
}
/// Length of the thumb and how far it is from the top of its track. The page
/// is `height` long and `shown` of it can be seen.
fn thumb_place(room: i32, shown: i32, height: i32, scroll: i32, least: i32) -> (i32, i32) {
    let reach = (height - shown).max(1) as i64;
    let size = ((room as i64 * shown as i64 / height.max(1) as i64) as i32).clamp(least, room);
    let travel = (room - size) as i64 * (scroll as i64).clamp(0, reach) / reach;
    (size, travel as i32)
}
fn thumb(h: HWND, height: i32, scroll: i32) -> Option<Thumb> {
    unsafe {
        let dpi = dpi_of(h);
        let mut client = RECT::default();
        GetClientRect(h, &mut client);
        let reach = height - client.bottom;
        let track = (scale(8, dpi), client.bottom - scale(8, dpi));
        let room = track.1 - track.0;
        if reach <= 0 || room <= scale(36, dpi) {
            return None;
        }
        let (size, travel) = thumb_place(room, client.bottom, height, scroll, scale(36, dpi));
        let width = shown_width(h);
        Some(Thumb {
            strip: RECT {
                left: width - scale(14, dpi),
                top: 0,
                right: width,
                bottom: client.bottom,
            },
            track,
            top: track.0 + travel,
            size,
            reach,
        })
    }
}
fn thumb_now(h: HWND) -> Option<Thumb> {
    let (height, scroll) = VIEW.with_borrow(|v| (v.height, v.scroll));
    thumb(h, height, scroll)
}
fn redraw_strip(h: HWND) {
    unsafe {
        let dpi = dpi_of(h);
        let mut strip = RECT::default();
        GetClientRect(h, &mut strip);
        strip.right = shown_width(h);
        strip.left = strip.right - scale(14, dpi);
        InvalidateRect(h, &strip, 0);
    }
}
fn set_hot(h: HWND, hot: bool) {
    if VIEW.with_borrow_mut(|v| std::mem::replace(&mut v.hot, hot)) == hot {
        return;
    }
    redraw_strip(h);
    if hot {
        unsafe {
            TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            });
        }
    }
}
/// The pointer on the scroll strip. Returns false when the press was elsewhere.
fn press_strip(h: HWND, x: i32, y: i32) -> bool {
    let Some(t) = thumb_now(h).filter(|t| x >= t.strip.left) else {
        return false;
    };
    if (t.top..t.top + t.size).contains(&y) {
        VIEW.with_borrow_mut(|v| v.drag = Some(y - t.top));
        unsafe { SetCapture(h) };
        redraw_strip(h);
    } else if y < t.top {
        scroll_by(48 - page_height());
    } else {
        scroll_by(page_height() - 48);
    }
    true
}
fn drag_strip(h: HWND, y: i32) -> bool {
    let Some(grip) = VIEW.with_borrow(|v| v.drag) else {
        return false;
    };
    if let Some(t) = thumb_now(h) {
        let room = (t.track.1 - t.track.0 - t.size).max(1) as i64;
        scroll_to(((y - grip - t.track.0) as i64 * t.reach as i64 / room) as i32);
    }
    true
}
/// Puts the page in its place. Only the given size can be seen.
pub fn place_view(x: i32, y: i32, width: i32, height: i32) {
    let h = view();
    unsafe {
        let bar = GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(h));
        MoveWindow(h, x, y, width + bar, height, 0);
        // Windows owns the region from here on.
        SetWindowRgn(h, CreateRectRgn(0, 0, width, height), 0);
    }
}
fn bar(h: HWND, page: i32) {
    let (height, scroll) = VIEW.with_borrow(|v| (v.height, v.scroll));
    let info = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
        nMin: 0,
        nMax: height - 1,
        nPage: page as u32,
        nPos: scroll,
        ..Default::default()
    };
    unsafe { SetScrollInfo(h, SB_VERT, &info, 1) };
}
/// The groups of the page in order, and the one at the top of the window.
pub fn groups() -> (Vec<String>, usize) {
    let dpi = dpi_of(view());
    VIEW.with_borrow(|v| {
        let top = unscale(v.scroll, dpi) + GROUP_TOP;
        let list = v.items.iter().zip(&v.blocks);
        let groups: Vec<_> = list
            .filter_map(|(item, block)| match item {
                Item::Group(name) => Some((name.clone(), block.area.y)),
                _ => None,
            })
            .collect();
        let now = groups.iter().rposition(|group| group.1 <= top).unwrap_or(0);
        (groups.into_iter().map(|group| group.0).collect(), now)
    })
}
/// Space above a group that was jumped to.
const GROUP_TOP: i32 = 16;
pub fn show_group(index: usize) {
    let place = VIEW.with_borrow(|v| {
        let list = v.items.iter().zip(&v.blocks);
        list.filter(|(item, _)| matches!(item, Item::Group(_)))
            .nth(index)
            .map(|(_, block)| block.area.y)
    });
    if let Some(y) = place {
        scroll_to(scale(y - GROUP_TOP, dpi_of(view())));
    }
}
/// Uses the tool with this command, as a click does.
pub fn press_tool(cmd: Cmd) -> bool {
    let find = |p: &Placed| (p.control.cmd == cmd).then_some(p.hwnd);
    let Some(h) = TOOLS.with_borrow(|t| t.iter().find_map(find)) else {
        return false;
    };
    unsafe { PostMessageW(h, BM_CLICK, 0, 0) != 0 }
}
pub fn scroll_to(target: i32) {
    let h = view();
    unsafe {
        let mut client = RECT::default();
        GetClientRect(h, &mut client);
        let moved = VIEW.with_borrow_mut(|v| {
            let next = target.clamp(0, (v.height - client.bottom).max(0));
            let moved = v.scroll - next;
            v.scroll = next;
            moved
        });
        if moved != 0 {
            ScrollWindowEx(
                h,
                0,
                moved,
                null(),
                null(),
                null_mut(),
                null_mut(),
                SW_SCROLLCHILDREN | SW_INVALIDATE,
            );
            // The thumb moved with the cards and belongs somewhere else now.
            redraw_strip(h);
            bar(h, client.bottom);
            UpdateWindow(h);
        }
    }
}
/// Pixels for a distance in units. Up and down cover the same distance, also
/// where a unit is one and a half pixels and halves would round one way only.
fn scroll_step(dips: i32, dpi: i32) -> i32 {
    scale(dips.abs(), dpi) * dips.signum()
}
pub fn scroll_by(dips: i32) {
    let dpi = dpi_of(view());
    let now = VIEW.with_borrow(|v| v.scroll);
    scroll_to(now + scroll_step(dips, dpi));
}
pub fn page_height() -> i32 {
    unsafe {
        let h = view();
        let mut client = RECT::default();
        GetClientRect(h, &mut client);
        unscale(client.bottom, dpi_of(h))
    }
}
/// Tab can reach a control that is outside the visible part.
fn reveal(h: HWND) {
    let page = view();
    unsafe {
        if GetParent(h) != page {
            return;
        }
        let mut r = RECT::default();
        let mut client = RECT::default();
        GetWindowRect(h, &mut r);
        MapWindowPoints(null_mut(), page, (&mut r as *mut RECT).cast(), 2);
        GetClientRect(page, &mut client);
        let margin = scale(48, dpi_of(page));
        let now = match VIEW.try_with(|v| v.try_borrow().map(|v| v.scroll)) {
            Ok(Ok(now)) => now,
            _ => return,
        };
        if r.top < margin {
            scroll_to(now + r.top - margin);
        } else if r.bottom > client.bottom - margin {
            scroll_to(now + r.bottom - client.bottom + margin);
        }
    }
}

fn paint_field(c: &Canvas, p: &Placed, area: Rect) {
    let pal = palette();
    let focused = unsafe { GetFocus() } == p.hwnd;
    if !p.control.caption.is_empty() {
        c.text(
            p.control.caption,
            Rect::new(area.x, area.y - CAPTION - 1, area.w, 16),
            12,
            pal.soft,
            false,
            DT_SINGLELINE | DT_VCENTER,
        );
    }
    if !p.control.edit() {
        return;
    }
    c.round(area, 4, pal.control, Some(pal.control_line));
    c.fill(
        Rect::new(
            area.x + 3,
            area.y + area.h - if focused { 2 } else { 1 },
            area.w - 6,
            if focused { 2 } else { 1 },
        ),
        if focused { pal.accent } else { pal.faint },
    );
    match p.control.kind {
        Kind::Number { unit, .. } => c.text(
            unit,
            Rect::new(area.x, area.y, area.w - 9, area.h),
            14,
            pal.soft,
            false,
            DT_RIGHT | DT_SINGLELINE | DT_VCENTER,
        ),
        _ => c.icon(
            "\u{E721}",
            Rect::new(area.x + 8, area.y, 20, area.h),
            14,
            pal.soft,
        ),
    }
}

/// The symbol of a plan, the same as in the message of the plan key.
fn paint_symbol(c: &Canvas, pal: &Palette, area: Rect, symbol: Symbol) -> bool {
    type Known = HashMap<(Symbol, i32, u32), Option<Vec<u32>>>;
    thread_local! { static KNOWN: RefCell<Known> = RefCell::new(HashMap::new()); }
    let size = 32;
    let spot = c.place(Rect::new(
        area.x + PAD - 4,
        area.y + (area.h - size) / 2,
        size,
        size,
    ));
    let side = spot.right - spot.left;
    KNOWN.with_borrow_mut(|known| {
        let picture = known.entry((symbol, side, pal.card)).or_insert_with(|| {
            let light = pal.card >> 8 & 0xff > 0x80;
            let made = emoji::pixels(side, symbol.emoji(), symbol.tint(light), pal.card);
            emoji::release();
            made
        });
        match picture {
            Some(pixels) => c.picture(spot.left, spot.top, side, pixels),
            None => return false,
        }
        true
    })
}

fn paint_card(c: &Canvas, pal: &Palette, block: &Block, card: &Card) {
    c.round(block.area, 5, pal.card, Some(pal.card_line));
    if card
        .symbol
        .is_some_and(|symbol| paint_symbol(c, pal, block.area, symbol))
    {
        // The picture says more than the icon.
    } else if !card.icon.is_empty() {
        c.icon(
            card.icon,
            Rect::new(block.area.x + PAD, block.area.y, 24, block.area.h),
            20,
            pal.ink,
        );
    }
    let mut r = Rect {
        h: 20,
        ..block.text
    };
    let line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    c.text(&card.title, r, 14, pal.ink, false, line);
    r.y += 20;
    r.h = block.detail;
    c.text(&card.detail, r, 12, pal.soft, false, DT_WORDBREAK);
    r.y += r.h;
    let bottom = block.text.y + block.text.h;
    if !card.warning.is_empty() {
        r.y += 2;
        r.h = bottom - r.y - if card.pills.is_empty() { 0 } else { 24 };
        c.text(&card.warning, r, 12, pal.warn, false, DT_WORDBREAK);
    }
    let mut x = block.text.x;
    for (tone, text) in &card.pills {
        let (ink, back) = pal.tone(*tone);
        let width = measure(text, 11, true, 600, 96).0 + 20;
        let area = Rect::new(x, bottom - 19, width, 19);
        c.round(area, 9, back, None);
        c.text(
            text,
            area,
            11,
            ink,
            true,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        );
        x += width + 6;
    }
}

fn paint_page(h: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        let dpi = dpi_of(h);
        let pal = palette();
        VIEW.with_borrow(|v| {
            // Page coordinates, moved by the scroll position.
            let mut area = ps.rcPaint;
            SetViewportOrgEx(dc, 0, -v.scroll, null_mut());
            area.top += v.scroll;
            area.bottom += v.scroll;
            let (top, bottom) = (unscale(area.top, dpi) - 30, unscale(area.bottom, dpi) + 30);
            buffered(dc, area, dpi, |c| {
                c.fill(Rect::new(0, top - 10, 6000, bottom - top + 20), pal.panel);
                for (block, item) in v.blocks.iter().zip(&v.items) {
                    if block.area.y > bottom || block.area.y + block.area.h < top {
                        continue;
                    }
                    match item {
                        Item::Group(title) => c.text(
                            title,
                            block.area,
                            14,
                            pal.ink,
                            true,
                            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                        ),
                        Item::Card(card) => paint_card(c, &pal, block, card),
                        Item::Keys(keys) => {
                            c.round(block.area, 5, pal.card, Some(pal.card_line));
                            for ((name, _), cell) in
                                keys.iter().zip(key_cells(block.area, keys.len()))
                            {
                                // A darker lower edge makes it look like a real key.
                                let key = Rect::new(cell.x, cell.y, KEY_CAP, cell.h);
                                c.round(key, 6, pal.control_line, None);
                                let top = Rect {
                                    h: key.h - 3,
                                    ..key
                                };
                                c.round(top, 6, pal.control, Some(pal.control_line));
                                let line = DT_CENTER | DT_SINGLELINE | DT_VCENTER;
                                c.text(name, top, 14, pal.ink, true, line);
                            }
                        }
                        Item::Empty(text) => {
                            c.round(block.area, 5, pal.card, Some(pal.card_line));
                            let r = Rect::new(
                                block.area.x + 20,
                                block.area.y + 24,
                                block.area.w - 40,
                                block.area.h - 24,
                            );
                            c.text(text, r, 14, pal.soft, false, DT_WORDBREAK | DT_CENTER);
                        }
                    }
                }
                for p in &v.placed {
                    if p.area.y < bottom + 20 && p.area.y + p.area.h > top - 20 {
                        paint_field(c, p, p.area);
                    }
                }
                if let Some(t) = thumb(h, v.height, v.scroll) {
                    let held = v.hot || v.drag.is_some();
                    let wide = scale(if held { 6 } else { 3 }, dpi);
                    let right = t.strip.right - scale(5, dpi);
                    let area = RECT {
                        left: right - wide,
                        top: t.top + v.scroll,
                        right,
                        bottom: t.top + t.size + v.scroll,
                    };
                    c.round_px(area, if held { pal.soft } else { pal.faint });
                }
            });
        });
        EndPaint(h, &ps);
    }
}

pub fn paint_control(item: &DRAWITEMSTRUCT) {
    let Some(control) = control_of(item.hwndItem) else {
        return;
    };
    let dpi = dpi_of(item.hwndItem);
    let pal = palette();
    let off = !control.enabled;
    let pressed = !off && item.itemState & ODS_SELECTED != 0;
    let hover = !off && HOVER.get() == item.hwndItem as usize;
    let ring = item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0;
    buffered_whole(item.hDC, item.rcItem, dpi, |c| {
        let w = unscale(item.rcItem.right, dpi);
        let h = unscale(item.rcItem.bottom, dpi);
        let all = Rect::new(0, 0, w, h);
        c.fill(
            Rect::new(0, 0, w + 2, h + 2),
            match control.back {
                Back::Card => pal.card,
                Back::Window => pal.window,
                Back::Notice(tone) => pal.tone(tone).1,
            },
        );
        let face = if pressed || hover {
            pal.control_hover
        } else {
            pal.control
        };
        // What cannot be used now has to look like it.
        let text_ink = if off { pal.faint } else { pal.ink };
        let mark_ink = if off { pal.faint } else { pal.soft };
        let line = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
        match control.kind {
            Kind::Nav { glyph, section, on } => {
                if on || hover || pressed {
                    c.round(all, 8, if on { pal.card } else { pal.hover }, None);
                }
                if on {
                    c.round(Rect::new(0, h / 2 - 9, 3, 18), 1, pal.accent, None);
                }
                // Short windows leave less room, so the picture gets smaller.
                let (top, size) = match h {
                    ..46 => (-1, 17),
                    46..52 => (1, 19),
                    _ => ((h - 40) / 2, 22),
                };
                c.icon(glyph, Rect::new(0, top, w, 26), size, pal.sections[section]);
                c.text(
                    &control.text,
                    Rect::new(2, h - 19, w - 4, 18),
                    12,
                    if on { pal.ink } else { pal.soft },
                    on,
                    DT_CENTER | line,
                );
            }
            Kind::Combo => {
                c.round(all, 4, face, Some(pal.control_line));
                let left = if control.glyph.is_empty() { 11 } else { 40 };
                if !control.glyph.is_empty() {
                    c.icon(control.glyph, Rect::new(11, 0, 20, h), 16, pal.accent);
                }
                c.text(
                    &control.text,
                    Rect::new(left, 0, w - 27 - left, h),
                    14,
                    text_ink,
                    false,
                    line,
                );
                c.icon("\u{E70D}", Rect::new(w - 26, 0, 16, h), 11, mark_ink);
            }
            Kind::Button { glyph, primary } => {
                let primary = primary && !off;
                let (fill, ink) = match (primary, pressed || hover) {
                    (true, false) => (pal.accent, pal.on_accent),
                    (true, true) => (pal.accent_hover, pal.on_accent),
                    _ => (face, text_ink),
                };
                c.round(all, 4, fill, (!primary).then_some(pal.control_line));
                if glyph.is_empty() {
                    c.text(&control.text, all, 14, ink, false, line | DT_CENTER);
                } else {
                    c.icon(glyph, Rect::new(11, 0, 18, h), 14, ink);
                    c.text(
                        &control.text,
                        Rect::new(37, 0, w - 43, h),
                        14,
                        ink,
                        false,
                        line,
                    );
                }
            }
            Kind::Icon(glyph, tone) => {
                if hover || pressed {
                    c.round(all, 4, pal.control_hover, None);
                }
                let ink = if control.enabled {
                    pal.tone(tone).0
                } else {
                    pal.control_line
                };
                c.icon(glyph, all, 15, ink);
            }
            Kind::Toggle(on) => {
                c.text(
                    &control.text,
                    Rect::new(0, 0, w - 52, h),
                    14,
                    text_ink,
                    false,
                    line | DT_RIGHT,
                );
                let track = Rect::new(w - 42, h / 2 - 10, 40, 20);
                let size = if hover { 14 } else { 12 };
                if on && !off {
                    c.round(track, 10, pal.accent, None);
                } else {
                    c.round(track, 10, pal.card, Some(pal.faint));
                }
                let x = if on { track.x + 30 } else { track.x + 10 };
                c.round(
                    Rect::new(x - size / 2, h / 2 - size / 2, size, size),
                    7,
                    if on && !off { pal.on_accent } else { mark_ink },
                    None,
                );
            }
            Kind::Number { .. } | Kind::Search => {}
        }
        if ring {
            // A frame made of four bars stays crisp at any scale.
            for r in [
                Rect::new(0, 0, w, 2),
                Rect::new(0, h - 2, w, 2),
                Rect::new(0, 0, 2, h),
                Rect::new(w - 2, 0, 2, h),
            ] {
                c.fill(r, pal.ink);
            }
        }
    });
}

pub fn edit_color(dc: HDC) -> isize {
    let pal = palette();
    unsafe {
        SetTextColor(dc, theme::colorref(pal.ink));
        SetBkColor(dc, theme::colorref(pal.control));
        SetDCBrushColor(dc, theme::colorref(pal.control));
        GetStockObject(DC_BRUSH) as isize
    }
}

unsafe extern "system" fn page_proc(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match msg {
            WM_PAINT => {
                paint_page(h);
                0
            }
            WM_ERASEBKGND => 1,
            WM_DRAWITEM if lp != 0 => {
                paint_control(&*(lp as *const DRAWITEMSTRUCT));
                1
            }
            WM_CTLCOLOREDIT => edit_color(wp as HDC),
            WM_NOTIFY if tip(lp) => 0,
            WM_COMMAND => {
                command(wp, lp as HWND);
                0
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK
                if press_strip(h, lp as i16 as i32, (lp >> 16) as i16 as i32) =>
            {
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                if !drag_strip(h, y) {
                    set_hot(h, thumb_now(h).is_some_and(|t| x >= t.strip.left));
                }
                0
            }
            WM_MOUSELEAVE => {
                set_hot(h, false);
                0
            }
            WM_LBUTTONUP => {
                if VIEW.with_borrow(|v| v.drag.is_some()) {
                    ReleaseCapture();
                }
                0
            }
            WM_CAPTURECHANGED => {
                if VIEW.with_borrow_mut(|v| v.drag.take()).is_some() {
                    redraw_strip(h);
                }
                0
            }
            WM_LBUTTONDOWN => {
                // The whole box of a number field accepts the click.
                let dpi = dpi_of(h);
                let point = (lp as i16 as i32, (lp >> 16) as i16 as i32);
                let field = VIEW.with_borrow(|v| {
                    let (x, y) = (unscale(point.0, dpi), unscale(point.1 + v.scroll, dpi));
                    v.placed
                        .iter()
                        .find(|p| p.control.edit() && p.area.contains(x, y))
                        .map(|p| p.hwnd)
                });
                focus_still(field.unwrap_or(h));
                0
            }
            WM_VSCROLL => {
                let now = VIEW.with_borrow(|v| v.scroll);
                match (wp & 0xffff) as i32 {
                    SB_LINEUP => scroll_by(-48),
                    SB_LINEDOWN => scroll_by(48),
                    SB_PAGEUP => scroll_by(48 - page_height()),
                    SB_PAGEDOWN => scroll_by(page_height() - 48),
                    SB_TOP => scroll_to(0),
                    SB_BOTTOM => scroll_to(i32::MAX / 2),
                    SB_THUMBTRACK | SB_THUMBPOSITION => {
                        let mut info = SCROLLINFO {
                            cbSize: size_of::<SCROLLINFO>() as u32,
                            fMask: SIF_TRACKPOS,
                            ..Default::default()
                        };
                        GetScrollInfo(h, SB_VERT, &mut info);
                        scroll_to(info.nTrackPos);
                    }
                    _ => scroll_to(now),
                }
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

/// Clicks and finished edits become commands that run after this message.
pub fn command(wp: usize, h: HWND) {
    let Some(control) = control_of(h) else {
        return;
    };
    let code = (wp >> 16) as u32;
    match control.kind {
        Kind::Number { .. } if code == EN_KILLFOCUS => commit(h),
        Kind::Search if code == EN_CHANGE && !CLEARING.get() => actions::post(control.cmd, h),
        Kind::Number { .. } | Kind::Search => {}
        _ if code == BN_CLICKED || code == BN_DOUBLECLICKED => actions::post(control.cmd, h),
        _ => {}
    }
}
/// Queues a changed number. An invalid one goes back to the confirmed value.
pub fn commit(h: HWND) {
    let Some(Control {
        kind: Kind::Number { value, max, .. },
        cmd,
        ..
    }) = control_of(h)
    else {
        return;
    };
    unsafe {
        if SendMessageW(h, EM_GETMODIFY, 0, 0) == 0 {
            return;
        }
        SendMessageW(h, EM_SETMODIFY, 0, 0);
        match parse(&text_of(h), max) {
            Some(next) if next == value => {}
            Some(next) => return actions::post(cmd.with_value(next), h),
            None => actions::post(Cmd::Invalid(max), h),
        }
        SetWindowTextW(h, wide(&value.to_string()).as_ptr());
    }
}
pub fn parse(text: &str, max: u32) -> Option<u32> {
    text.trim().parse().ok().filter(|n| *n <= max)
}
pub fn text_of(h: HWND) -> String {
    let mut buffer = [0u16; 128];
    let n = unsafe { GetWindowTextW(h, buffer.as_mut_ptr(), 128) };
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}
/// Enter saves, Escape restores and the arrows change by one.
pub fn key(h: HWND, key: usize) -> bool {
    let Some(control) = control_of(h) else {
        return false;
    };
    let (value, max) = match control.kind {
        Kind::Number { value, max, .. } => (value, max),
        Kind::Search if key == VK_ESCAPE as usize => {
            unsafe { SetWindowTextW(h, w!("")) };
            return true;
        }
        _ => return false,
    };
    unsafe {
        match key as u16 {
            VK_RETURN => commit(h),
            VK_ESCAPE => {
                SetWindowTextW(h, wide(&value.to_string()).as_ptr());
                SendMessageW(h, EM_SETMODIFY, 0, 0);
            }
            VK_UP | VK_DOWN => {
                let now = parse(&text_of(h), max).unwrap_or(value);
                let next = if key as u16 == VK_UP {
                    (now + 1).min(max)
                } else {
                    now.saturating_sub(1)
                };
                SetWindowTextW(h, wide(&next.to_string()).as_ptr());
                SendMessageW(h, EM_SETMODIFY, 1, 0);
            }
            _ => return false,
        }
        SendMessageW(h, EM_SETSEL, 0, -1);
    }
    true
}

pub fn create_page(main: HWND) -> bool {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(page_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: w!("WinhancePage"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            w!("WinhancePage"),
            w!("Definições de energia"),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            main,
            900usize as HMENU,
            instance,
            null(),
        );
        VIEW.with_borrow_mut(|v| v.hwnd = h as usize);
        !h.is_null()
    }
}
pub fn retheme() {
    theme_control(view());
    theme_control(tip_window());
}

/// A popup menu under the control that opened it. Empty labels are separators.
pub struct Choice {
    pub text: String,
    pub on: bool,
    pub enabled: bool,
}
pub fn choice(text: impl Into<String>, on: bool) -> Choice {
    Choice {
        text: text.into(),
        on,
        enabled: true,
    }
}
pub fn menu(main: HWND, anchor: HWND, side: bool, items: &[Choice]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        for (index, item) in items.iter().enumerate() {
            if item.text.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                continue;
            }
            let mut flags = if item.on { MF_CHECKED } else { MF_STRING };
            if !item.enabled {
                flags |= MF_GRAYED;
            }
            AppendMenuW(
                menu,
                flags,
                index + 1,
                wide(&item.text.replace('&', "&&")).as_ptr(),
            );
        }
        let mut r = RECT::default();
        GetWindowRect(anchor, &mut r);
        let (x, y, align) = if side {
            (r.right, r.bottom, TPM_BOTTOMALIGN)
        } else {
            (r.left, r.bottom + 2, 0)
        };
        // Near the edge of the screen the menu opens above, not over the button.
        let around = TPMPARAMS {
            cbSize: size_of::<TPMPARAMS>() as u32,
            rcExclude: r,
        };
        let picked = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL | align,
            x,
            y,
            main,
            &around,
        );
        DestroyMenu(menu);
        if picked == 0 {
            // A click on the same button only closes the menu.
            for button in [WM_LBUTTONDOWN, WM_LBUTTONDBLCLK] {
                let mut msg = MSG::default();
                if PeekMessageW(&mut msg, anchor, button, button, PM_REMOVE) != 0
                    && msg.message == WM_QUIT
                {
                    // The request to end the program ignores the filter.
                    PostQuitMessage(msg.wParam as i32);
                    break;
                }
            }
        }
        (picked as usize).checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, controls: Vec<Control>) -> Item {
        Item::Card(Card {
            symbol: None,
            icon: "\u{E950}",
            title: title.into(),
            detail: "Uma descrição suficientemente longa para precisar de mais do que uma linha \
                     quando a janela é estreita e os controlos ocupam espaço."
                .into(),
            pills: vec![(Tone::Good, "Recomendado"), (Tone::Plain, "Predefinição")],
            warning: "Guardado: corrente 0%".into(),
            controls,
        })
    }
    fn pair() -> Vec<Control> {
        ["Ligado", "Na bateria"]
            .map(|c| Control::combo("Valor", 170, Cmd::Refresh).caption(c))
            .into()
    }

    #[test]
    fn a_page_down_and_a_page_up_end_where_they_started() {
        for dpi in [96, 120, 144, 168, 192] {
            for dips in 1..900 {
                assert_eq!(
                    scroll_step(dips, dpi),
                    -scroll_step(-dips, dpi),
                    "{dips} at {dpi}"
                );
            }
        }
        assert_eq!(scroll_step(0, 144), 0);
    }
    #[test]
    fn scroll_thumb_reaches_both_ends_and_never_leaves_its_track() {
        for (room, shown, height) in [(700, 716, 4000), (500, 516, 530), (700, 716, 90_000)] {
            let reach = height - shown;
            let (size, top) = thumb_place(room, shown, height, 0, 45);
            assert!((45..=room).contains(&size));
            assert_eq!(top, 0);
            assert_eq!(thumb_place(room, shown, height, reach, 45).1, room - size);
            // The space for the message at the bottom lets the page go a little further.
            assert_eq!(
                thumb_place(room, shown, height, reach + 60, 45).1,
                room - size
            );
            let mut last = 0;
            for scroll in (0..=reach).step_by(7) {
                let now = thumb_place(room, shown, height, scroll, 45).1;
                assert!(now >= last && now + size <= room);
                last = now;
            }
        }
    }
    #[test]
    fn cards_start_under_the_title_in_wide_windows() {
        let items = [card("A", pair())];
        for width in [760, 1040, 1424, 2400] {
            let (blocks, _, _) = arrange(&items, width, 96);
            assert_eq!(blocks[0].area.x, MARGIN, "{width}");
            assert!(blocks[0].area.w <= MAX_WIDTH);
        }
    }
    #[test]
    fn cards_and_controls_never_overlap_at_any_width_or_scale() {
        let wide = |text: &str| Control::combo(text, 270, Cmd::Refresh).caption("Na bateria");
        let icon = || Control::icon("x", Tone::Good, "Usar", Cmd::Refresh);
        let items = [
            Item::Group("Um".into()),
            card("A", pair()),
            card("B", vec![]),
            // Two long lists with their two picture buttons, as on the power page.
            card("W", vec![icon(), icon(), wide("Um"), wide("Dois")]),
            Item::Group("Dois".into()),
            card("C", vec![Control::toggle(true, "C", Cmd::Refresh)]),
            Item::Keys(
                (1..=12)
                    .map(|n| (format!("F{n}"), Control::combo("Valor", 0, Cmd::Refresh)))
                    .collect(),
            ),
            Item::Empty("Nada".into()),
        ];
        for dpi in [96, 120, 144, 192] {
            for width in [600, 640, 730, 900, 1100, 1800] {
                let (blocks, controls, height) = arrange(&items, width, dpi);
                for two in blocks.windows(2) {
                    assert!(two[0].area.y + two[0].area.h <= two[1].area.y);
                }
                let last = blocks.last().unwrap().area;
                assert!(last.y + last.h <= height);
                for (control, area) in &controls {
                    let inside = blocks.iter().find(|b| {
                        b.area.contains(area.x, area.y)
                            && b.area.contains(area.x + area.w - 1, area.y + area.h - 1)
                    });
                    let block = inside.expect("control outside its card");
                    let text = block.text;
                    let caption = if control.caption.is_empty() {
                        0
                    } else {
                        CAPTION
                    };
                    assert!(
                        area.x >= text.x + text.w || area.y - caption >= text.y + text.h,
                        "{width} at {dpi}: {area:?} covers {text:?}"
                    );
                }
                for two in controls.windows(2) {
                    let (a, b) = (two[0].1, two[1].1);
                    assert!(a.y != b.y || a.x + a.w <= b.x);
                }
            }
        }
    }

    #[test]
    fn controls_keep_their_windows_when_others_change() {
        let place = |control: &Control| (control.clone(), Rect::new(0, 0, 10, 10));
        let switch = |id, on| Control::toggle(on, id, Cmd::Tweak(id, usize::from(!on)));
        let mut old = Vec::new();
        for (index, control) in [switch("a", false), switch("b", false), switch("c", true)]
            .into_iter()
            .enumerate()
        {
            old.push(Placed {
                area: place(&control).1,
                control,
                dpi: 96,
                hwnd: (index + 1) as HWND,
                label: null_mut(),
            });
        }
        // The clicked switch asks for the opposite next time.
        let clicked = [switch("a", false), switch("b", true), switch("c", true)];
        let clicked: Vec<_> = clicked.iter().map(place).collect();
        assert_eq!(pair_up(&old, &clicked, &[]), [Some(0), Some(1), Some(2)]);
        // A new button before them, and one switch that is gone.
        let close = Control::button("Fechar", "", Cmd::CloseNotice);
        let moved = [close, switch("b", true), switch("c", true)];
        let moved: Vec<_> = moved.iter().map(place).collect();
        // It takes over the free window, unless that one is in use.
        assert_eq!(pair_up(&old, &moved, &[]), [Some(0), Some(1), Some(2)]);
        let first = old[0].hwnd;
        assert_eq!(pair_up(&old, &moved, &[first]), [None, Some(1), Some(2)]);
        // A button never becomes a text field.
        let kind = Kind::Number {
            value: 1,
            max: 100,
            unit: "%",
        };
        let field = [place(&Control::new(kind, "", 90, Cmd::Refresh))];
        assert_eq!(pair_up(&old, &field, &[]), [None]);
        // Two buttons for the same option never share a window.
        let twice: Vec<_> = [switch("a", false), switch("a", false)]
            .iter()
            .map(place)
            .collect();
        assert_eq!(pair_up(&old, &twice, &[]), [Some(0), Some(1)]);
    }

    #[test]
    fn numbers_accept_zero_and_reject_out_of_range_values() {
        assert_eq!(parse("0", 100), Some(0));
        assert_eq!(parse("100", 100), Some(100));
        for bad in ["", "101", "-1", "1.5", "x"] {
            assert_eq!(parse(bad, 100), None);
        }
    }
}
