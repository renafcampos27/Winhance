//! Content of each page, in the order and groups of the original Winhance.
use crate::actions::Cmd;
use crate::automation::{Config, file_name};
use crate::catalog::{self, Entry};
use crate::editor::Setting;
use crate::mode::{self, Mode};
use crate::model::{Plan, Screen, Snapshot, difference};
use crate::rules::Change;
use crate::saver::Part;
use crate::software::{self, Task, Way};
use crate::theme::Tone;
use crate::tweaks::{self, Place, Tweak};
use crate::ui::{Card, Control, Item, Kind};
use crate::{App, keys, options, power, system};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::{Win32::UI::WindowsAndMessaging::FindWindowW, core::w};
use winhance_power::{Guid, overlay};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Plans,
    Energy,
    Processor,
    Screens,
    Automation,
    Keys,
    Privacy,
    System,
    Customize,
    Apps,
    Settings,
}
pub const PAGES: [Page; 11] = [
    Page::Plans,
    Page::Energy,
    Page::Processor,
    Page::Screens,
    Page::Automation,
    Page::Keys,
    Page::Privacy,
    Page::System,
    Page::Customize,
    Page::Apps,
    Page::Settings,
];
impl Page {
    pub fn index(self) -> usize {
        PAGES.iter().position(|page| *page == self).unwrap_or(0)
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Plans => "\u{E8FD}",
            Self::Energy => "\u{E7E8}",
            Self::Processor => "\u{E950}",
            Self::Screens => "\u{E7F4}",
            Self::Automation => "\u{E945}",
            Self::Keys => "\u{E765}",
            Self::Privacy => "\u{EA18}",
            Self::System => "\u{EC4A}",
            Self::Customize => "\u{E771}",
            Self::Apps => "\u{E71D}",
            Self::Settings => "\u{E713}",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Plans => "Planos",
            Self::Energy => "Energia",
            Self::Processor => "Processador",
            Self::Screens => "Ecrãs",
            Self::Automation => "Automação",
            Self::Keys => "Teclas",
            Self::Privacy => "Privacidade",
            Self::System => "Sistema",
            Self::Customize => "Personalizar",
            Self::Apps => "Aplicações",
            Self::Settings => "Definições",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Plans => "Planos de energia",
            Self::Keys => "Teclas de função",
            Self::Privacy => "Privacidade e segurança",
            Self::System => "Desempenho e sistema",
            Self::Apps => "Aplicações e funcionalidades",
            other => other.name(),
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Plans => "Ative, edite e organize os planos instalados no Windows",
            Self::Energy => "Ecrã, suspensão, USB, botões e bateria de cada plano",
            Self::Processor => "Velocidade, boost e núcleos de cada plano",
            Self::Screens => "Frequência de cada ecrã em cada plano",
            Self::Automation => "Mude de plano com o carregador, a bateria e as aplicações",
            Self::Keys => "Escolha o que faz cada tecla, de F1 a F12",
            Self::Privacy => "O que o Windows recolhe, mostra e partilha",
            Self::System => "Jogos, serviços, tarefas, efeitos, atualizações, som e notificações",
            Self::Customize => "Explorador, barra de tarefas, menu Iniciar e tema",
            Self::Apps => "Instale ou remova aplicações e componentes do Windows",
            Self::Settings => "Aspeto, arranque, atalhos do ícone e cópias",
        }
    }
    /// Pages without commands start right below the title.
    pub fn has_commands(self) -> bool {
        self.per_plan() || self.option_page() || matches!(self, Self::Apps | Self::Plans)
    }
    pub fn option_page(self) -> bool {
        matches!(self, Self::Privacy | Self::System | Self::Customize)
    }
    /// Parts of the longer pages.
    pub fn tabs(self) -> &'static [&'static str] {
        match self {
            Self::Privacy => &["Windows", "Inteligência artificial"],
            Self::System => &[
                "Jogos",
                "Serviços",
                "Tarefas",
                "Efeitos",
                "Atualizações",
                "Som",
                "Notificações",
            ],
            Self::Customize => &["Explorador", "Barra de tarefas", "Menu Iniciar", "Tema"],
            Self::Apps => &["Do Windows", "Funcionalidades", "Outras"],
            _ => &[],
        }
    }
    /// These pages show the values of one chosen plan.
    pub fn per_plan(self) -> bool {
        matches!(self, Self::Energy | Self::Processor)
    }
}

/// Every value field has the same width, so the two columns line up on all cards.
const FIELD: i32 = 190;
pub const REPAIR_HINT: &str = "Escreve no Windows os valores que guardou no Winhance para este \
                               plano. Os valores guardados não mudam.";
/// The same text with a capital first letter, to stand on its own.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}
/// Width of a list that shows the longest of these values, within limits.
fn list_width(values: &[&str], least: i32, most: i32) -> i32 {
    let longest = values
        .iter()
        .map(|text| crate::theme::measure(text, 14, false, 4000, 96).0);
    // Letters are a little wider on screens scaled to 125 or 175 percent.
    (longest.max().unwrap_or(0) * 106 / 100 + 42).clamp(least, most)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Installed,
    Missing,
}
pub const FILTERS: [Filter; 3] = [Filter::All, Filter::Installed, Filter::Missing];
impl Filter {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "Todas",
            Self::Installed => "Instaladas",
            Self::Missing => "Por instalar",
        }
    }
}

/// Which options of Windows a page lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Show {
    All,
    /// A recommendation exists and Windows has another state.
    Advice,
    /// Windows no longer has the state it starts with.
    Changed,
}
pub const SHOWS: [Show; 3] = [Show::All, Show::Advice, Show::Changed];
impl Show {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "Todas",
            Self::Advice => "Fora do recomendado",
            Self::Changed => "Alteradas",
        }
    }
    /// An unknown state is in neither list, because nothing can be said about it.
    fn keeps(self, tweak: &Tweak, now: Option<usize>) -> bool {
        let differs = |wanted: Option<usize>| wanted.is_some() && now.is_some() && now != wanted;
        match self {
            Self::All => true,
            Self::Advice => differs(tweak.recommended),
            Self::Changed => differs(tweak.default),
        }
    }
    fn nothing(self) -> &'static str {
        match self {
            Self::All => "Nenhuma opção corresponde à pesquisa. Prima Esc para a apagar.",
            Self::Advice => "Aqui, todas as opções com recomendação já a seguem.",
            Self::Changed => "Aqui, nenhuma opção foi alterada em relação ao Windows de origem.",
        }
    }
}

/// Lower case without accents, so that "ecra" finds "Ecrã".
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// "OneDrive" as "One Drive", so that both words are found.
fn parted(text: &str) -> String {
    let mut parts = String::with_capacity(text.len() + 8);
    let mut small = false;
    for c in text.chars() {
        if small && c.is_uppercase() {
            parts.push(' ');
        }
        small = c.is_lowercase();
        parts.push(c);
    }
    parts
}
/// What the person typed. Every word has to be found, in any order.
struct Find {
    words: Vec<String>,
    /// Also inside of words.
    inside: bool,
}
impl Find {
    fn new(text: &str, inside: bool) -> Self {
        let words = plain(text).split_whitespace().map(str::to_owned).collect();
        Self { words, inside }
    }
    fn nothing(&self) -> bool {
        self.words.is_empty()
    }
    fn hits(&self, texts: &[&str]) -> bool {
        let texts: Vec<String> = texts
            .iter()
            .flat_map(|text| [plain(text), plain(&parted(text))])
            .collect();
        self.words.iter().all(|word| {
            texts.iter().any(|text| {
                text.match_indices(word.as_str()).any(|(at, _)| {
                    let before = text[..at].chars().next_back();
                    self.inside || !before.is_some_and(char::is_alphanumeric)
                })
            })
        })
    }
}

pub fn build(app: &App) -> Vec<Item> {
    if !app.search.trim().is_empty() {
        // "tema" means the word, not "sistema". Only without such a word do parts count.
        let results = [false, true]
            .map(|inside| Find::new(&app.search, inside))
            .iter()
            .map(|find| everywhere(app, find))
            .find(|items| !items.is_empty());
        return results.unwrap_or_else(|| {
            let text = if app.page.option_page() && app.show != Show::All {
                "Nada corresponde à pesquisa com este filtro. Prima Esc para a apagar."
            } else {
                "Nada no Winhance corresponde à pesquisa. Prima Esc para a apagar."
            };
            vec![Item::Empty(text.into())]
        });
    }
    let none = Find::new("", false);
    match app.page {
        page if page.option_page() => options_page(app.page, &app.data, &none, app.tab, app.show),
        Page::Apps => software_page(app, &none),
        Page::Plans => plans(&app.data, app.early),
        page => content(page, &app.data, app.light),
    }
}
fn content(page: Page, data: &Snapshot, light: bool) -> Vec<Item> {
    match page {
        Page::Plans => plans(data, None),
        Page::Energy => settings(data, |entry| !entry.processor(), |_| true),
        Page::Processor => settings(data, Entry::processor, |_| false),
        Page::Screens => screens(data),
        Page::Automation => automation(data),
        Page::Keys => function_keys(data),
        _ => preferences(data, light),
    }
}
/// The results of the open page come first. Those of the others say where they live.
fn everywhere(app: &App, find: &Find) -> Vec<Item> {
    let mut pages = PAGES.to_vec();
    pages.sort_by_key(|page| *page != app.page);
    let filtered = app.page.option_page() && app.show != Show::All;
    let mut results = Vec::new();
    for page in pages {
        let here = page == app.page;
        if filtered && !page.option_page() {
            // The filter only means something for the options of Windows.
            continue;
        }
        let items = match page {
            Page::Energy | Page::Processor => {
                let right = |entry: &Entry| entry.processor() == (page == Page::Processor);
                let hit = |entry: &Entry| {
                    find.hits(&[&entry.title, &entry.detail, &entry.group, entry.section()])
                };
                let saver = |part: Part| {
                    page == Page::Energy && find.hits(&[part.title(), part.detail(), "Bateria"])
                };
                settings(&app.data, |entry| right(entry) && hit(entry), saver)
            }
            page if page.option_page() => options_page(page, &app.data, find, 0, app.show),
            Page::Apps if here => software_page(app, find),
            Page::Apps => apps_found(find),
            Page::Plans => only(plans(&app.data, app.early), find),
            page => only(content(page, &app.data, app.light), find),
        };
        if matches!(items.as_slice(), [] | [Item::Empty(_)]) {
            continue;
        }
        let plan = match app.data.editing.and_then(|id| app.data.plan(id)) {
            Some(plan) if page.per_plan() => format!(" · {}", plan.name),
            _ => String::new(),
        };
        results.extend(items.into_iter().map(|item| match item {
            Item::Group(name) if !here => Item::Group(format!("{} · {name}{plan}", page.name())),
            item => item,
        }));
    }
    results
}
/// The cards of a short page that match, each group with its title.
fn only(items: Vec<Item>, find: &Find) -> Vec<Item> {
    let mut kept = Vec::new();
    let mut group = String::new();
    let mut shown = true;
    for item in items {
        let item = match item {
            Item::Group(name) => {
                (group, shown) = (name, false);
                continue;
            }
            Item::Card(card) => {
                let hit = find.hits(&[&card.title, &card.detail, &group]);
                hit.then_some(Item::Card(card))
            }
            Item::Keys(keys) => {
                let hit = |(key, control): &(String, Control)| find.hits(&[key, &control.name]);
                let keys: Vec<_> = keys.into_iter().filter(hit).collect();
                (!keys.is_empty()).then_some(Item::Keys(keys))
            }
            Item::Empty(_) => None,
        };
        if let Some(item) = item {
            if !shown {
                kept.push(Item::Group(group.clone()));
                shown = true;
            }
            kept.push(item);
        }
    }
    // Cards before the first title still need one for the name of the page.
    if kept
        .first()
        .is_some_and(|item| !matches!(item, Item::Group(_)))
    {
        kept.insert(0, Item::Group("Geral".into()));
    }
    kept
}
/// Reading which apps are installed takes a while, so the others pages only point there.
fn apps_found(find: &Find) -> Vec<Item> {
    let hit = |app: &&software::App| find.hits(&[&app.name, &app.detail, &app.group]);
    let found: Vec<&str> = software::all()
        .iter()
        .filter(hit)
        .map(|app| &*app.name)
        .collect();
    let detail = match found.as_slice() {
        [] => return Vec::new(),
        [one] => (*one).to_owned(),
        [first, second] => format!("{first} e {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} e mais {}", rest.len()),
    };
    let title = match found.len() {
        1 => "1 aplicação encontrada".into(),
        n => format!("{n} aplicações encontradas"),
    };
    vec![
        Item::Group("Instalar ou remover".into()),
        Item::Card(Card {
            icon: Page::Apps.glyph(),
            title,
            detail,
            controls: vec![
                Control::button("Ver", "", Cmd::SeeApps).named("Ver as aplicações encontradas"),
            ],
            ..Default::default()
        }),
    ]
}

static IDLE_SHOWN: AtomicBool = AtomicBool::new(false);
pub fn idle_shown() -> bool {
    IDLE_SHOWN.load(Relaxed)
}
pub fn show_idle(on: bool) {
    IDLE_SHOWN.store(on, Relaxed);
}

/// Groups keep the position of their first card.
fn grouped<'a>(cards: impl Iterator<Item = (&'a str, Card)>, empty: &str) -> Vec<Item> {
    let mut groups: Vec<(&str, Vec<Item>)> = Vec::new();
    for (name, card) in cards {
        match groups.iter_mut().find(|(known, _)| *known == name) {
            Some((_, cards)) => cards.push(Item::Card(card)),
            None => groups.push((name, vec![Item::Card(card)])),
        }
    }
    if groups.is_empty() {
        return vec![Item::Empty(empty.into())];
    }
    groups
        .into_iter()
        .flat_map(|(name, cards)| std::iter::once(Item::Group(name.into())).chain(cards))
        .collect()
}

fn options_page(page: Page, data: &Snapshot, find: &Find, tab: usize, show: Show) -> Vec<Item> {
    let here = |tweak: &&&'static Tweak| {
        if !show.keeps(tweak, data.tweaks.get(&tweak.id)) {
            return false;
        }
        let (home, part) = match tweak.page {
            Place::Privacy => (Page::Privacy, usize::from(tweak.intelligence())),
            Place::Games => (Page::System, 0),
            Place::Services => (Page::System, 1),
            Place::Tasks => (Page::System, 2),
            Place::Effects => (Page::System, 3),
            Place::Updates => (Page::System, 4),
            Place::Sound => (Page::System, 5),
            Place::Notices => (Page::System, 6),
            Place::Explorer => (Page::Customize, 0),
            Place::Taskbar => (Page::Customize, 1),
            Place::Start => (Page::Customize, 2),
            Place::Theme => (Page::Customize, 3),
        };
        home == page
            && if find.nothing() {
                tab == part
            } else {
                find.hits(&[&tweak.title, &tweak.detail, &tweak.group])
            }
    };
    let cards = tweaks::all().iter().filter(here);
    grouped(
        cards.map(|tweak| (&*tweak.group, tweak_card(tweak, data))),
        show.nothing(),
    )
}
fn tweak_icon(tweak: &Tweak) -> &'static str {
    let id = &*tweak.id;
    let has = |words: &[&str]| words.iter().any(|word| id.contains(word));
    match tweak.page {
        Place::Services => "\u{E912}",
        Place::Tasks => "\u{E823}",
        Place::Effects => "\u{E7F4}",
        Place::Updates => "\u{E895}",
        Place::Sound => "\u{E767}",
        Place::Notices => "\u{EA8F}",
        Place::Games if has(&["virtualization", "memory-integrity"]) => "\u{E72E}",
        Place::Games if has(&["hotkey"]) => "\u{E765}",
        Place::Games if has(&["mouse"]) => "\u{E962}",
        Place::Games if has(&["network", "nagle"]) => "\u{E774}",
        Place::Games if has(&["cpu", "win32", "responsiveness", "svchost"]) => "\u{E950}",
        Place::Games => "\u{E7FC}",
        _ if has(&["lock-screen", "uac", "security", "defender"]) => "\u{E72E}",
        _ if has(&["edge"]) => "\u{E774}",
        _ if tweak.intelligence() => "\u{E99A}",
        _ if has(&["search"]) => "\u{E721}",
        _ if has(&["speech", "voice"]) => "\u{E720}",
        _ if has(&["location"]) => "\u{E819}",
        _ if has(&["camera"]) => "\u{E722}",
        _ if has(&["inking", "typing"]) => "\u{E76D}",
        _ if has(&["diagnos", "telemetry", "feedback"]) => "\u{E9D9}",
        _ if has(&["timeline", "history", "activity", "recent"]) => "\u{E81C}",
        _ if has(&["notif", "suggest", "content", "advert", "ads-"]) => "\u{EA8F}",
        Place::Privacy => "\u{EA18}",
        _ if has(&["desktop-icon", "folder", "nav-"]) => "\u{E8B7}",
        _ if has(&["context-menu", "ownership"]) => "\u{E8FD}",
        _ if has(&["date", "week", "decimal", "separator", "measure"]) => "\u{E787}",
        Place::Explorer => "\u{EC50}",
        Place::Taskbar => "\u{E90E}",
        Place::Start => "\u{E80A}",
        Place::Theme => "\u{E790}",
    }
}
fn tweak_card(tweak: &'static Tweak, data: &Snapshot) -> Card {
    let id = &*tweak.id;
    let now = data.tweaks.get(id);
    let blocked = data.tweaks.blocked(tweak);
    let admin = tweak.admin();
    let mut pills = Vec::new();
    if admin {
        pills.push((Tone::Warn, "Administrador"));
    }
    if tweak.choice {
        pills.push((Tone::Accent, "Preferência"));
    }
    let recommended = now.is_some() && now == tweak.recommended;
    let default = now.is_some() && now == tweak.default;
    if recommended {
        pills.push((Tone::Good, "Recomendado"));
    }
    if default {
        pills.push((Tone::Plain, "Predefinição"));
    }
    // Windows shows the state of some tasks only to administrators.
    let hidden = now.is_none() && tweak.tasks();
    if now.is_none() {
        let text = if hidden {
            "Desconhecido"
        } else {
            "Personalizado"
        };
        pills.push((Tone::Plain, text));
    }
    let note = match &blocked {
        Some(reason) => format!(". {reason}"),
        None if admin => ". Pede autorização de administrador".into(),
        None => String::new(),
    };
    let mut controls = Vec::new();
    if tweak.toggle && !hidden {
        let on = now == Some(1);
        let toggle = Control::toggle(on, &tweak.title, Cmd::Tweak(id, usize::from(!on)));
        let name = format!("{}{note}", toggle.name);
        controls.push(toggle.named(name));
    } else {
        for (glyph, tone, same, wanted, word) in [
            (
                "\u{E735}",
                Tone::Good,
                recommended,
                tweak.recommended,
                "recomendada",
            ),
            (
                "\u{E7A7}",
                Tone::Plain,
                default,
                tweak.default,
                "predefinida",
            ),
        ] {
            let real = |state: &usize| tweak.names().any(|(known, _)| known == *state);
            if let Some(state) = wanted.filter(real) {
                let name = tweak.state_name(Some(state));
                let text = format!("{}: usar a opção {word}, {name}", tweak.title);
                let icon = Control::icon(glyph, tone, text, Cmd::Tweak(id, state));
                controls.push(icon.enabled(!same));
            }
        }
        let text = tweak.state_name(now).to_owned();
        let name = format!("{}: {text}{note}", tweak.title);
        let width = list_width(&[&text], 230, 320);
        controls.push(Control::combo(text, width, Cmd::PickTweak(id)).named(name));
    }
    if blocked.is_some() {
        controls = controls.into_iter().map(|c| c.enabled(false)).collect();
    }
    Card {
        symbol: None,
        icon: tweak_icon(tweak),
        title: tweak.title.clone(),
        detail: tweak.detail.clone(),
        pills,
        warning: match blocked {
            None if hidden => "O Windows só mostra o estado desta tarefa a administradores.".into(),
            blocked => blocked.unwrap_or_default(),
        },
        controls,
    }
}

fn software_page(app: &App, find: &Find) -> Vec<Item> {
    let none = software::Found::default();
    let found = app.apps.found.as_ref().unwrap_or(&none);
    let here = |item: &&'static software::App| {
        if find.nothing() {
            item.kind as usize == app.tab
        } else {
            find.hits(&[&item.name, &item.detail, &item.group])
        }
    };
    let cards = software::all().iter().filter(here).filter_map(|item| {
        let state = found.installed(item);
        let hidden = match app.filter {
            Filter::All => false,
            Filter::Installed => state == Some(false),
            Filter::Missing => state == Some(true),
        };
        (!hidden).then(|| (&*item.group, software_card(item, state, app.apps.work)))
    });
    grouped(cards, "Nenhuma aplicação corresponde a esta escolha.")
}
fn software_card(
    item: &'static software::App,
    state: Option<bool>,
    work: Option<&'static str>,
) -> Card {
    let mut pills = vec![match state {
        Some(true) => (Tone::Good, "Instalada"),
        Some(false) => (Tone::Plain, "Não instalada"),
        None => (Tone::Plain, "A verificar…"),
    }];
    if item.last && state == Some(true) {
        pills.push((Tone::Warn, "Sem reinstalação"));
    }
    if work == Some(&*item.id) {
        pills.push((Tone::Accent, "Em curso…"));
    }
    let mut controls = Vec::new();
    if let Some(installed) = state {
        let task = if installed {
            Task::Remove
        } else {
            Task::Install
        };
        let (text, glyph) = match (task, item.way(task)) {
            (_, Way::None) => ("", ""),
            (_, Way::Site) => ("Página", "\u{E774}"),
            (Task::Remove, _) => ("Remover", "\u{E74D}"),
            (Task::Install, _) => ("Instalar", "\u{E896}"),
        };
        if !text.is_empty() {
            controls.push(
                Control::button(text, glyph, Cmd::Software(task, &item.id))
                    .at_least(108)
                    .named(format!("{text}: {}", item.name))
                    .enabled(work.is_none()),
            );
        }
    }
    Card {
        symbol: None,
        icon: match item.kind {
            software::Kind::Windows => "\u{E71D}",
            software::Kind::Feature => "\u{E950}",
            software::Kind::Other => "\u{E7B8}",
        },
        title: item.name.clone(),
        detail: item.detail.clone(),
        pills,
        warning: String::new(),
        controls,
    }
}

fn range(plan: &Plan) -> String {
    let side = |i: usize| Some(format!("{}% a {}%", plan.min[i]?, plan.max[i]?));
    match (side(0), side(1)) {
        (Some(ac), Some(dc)) if ac == dc => format!("Processador de {ac}"),
        (Some(ac), Some(dc)) => format!("Processador de {ac} na corrente e de {dc} na bateria"),
        (Some(one), None) | (None, Some(one)) => format!("Processador de {one}"),
        _ => "Valores do processador indisponíveis".into(),
    }
}

/// The saved frequencies of a plan. Different ones name their screen.
fn rate_text(rates: &[(String, u32)], screens: &[Screen]) -> Option<String> {
    let first = rates.first()?.1;
    if rates.iter().all(|rate| rate.1 == first) {
        return Some(format!("Ecrã a {first} Hz"));
    }
    let find = |id: &str| {
        screens
            .iter()
            .find(|screen| screen.id.eq_ignore_ascii_case(id))
    };
    let mut parts: Vec<String> = Vec::new();
    for (id, hertz) in rates {
        // The panel of a laptop can get another number from Windows.
        let screen = find(id).or_else(|| find(&winhance_power::panel::replacement(id)?));
        let name = screen.map_or("Outro ecrã", |screen| &screen.name);
        let part = format!("{name} a {hertz} Hz");
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    Some(parts.join(" · "))
}

fn plans(data: &Snapshot, early: Option<Guid>) -> Vec<Item> {
    // Windows uses the new plan already, though its values are still being checked.
    let active_now = early.or(data.active);
    let follows = data.prefs.enabled(overlay::FOLLOWS);
    let mut items = vec![Item::Group("Planos instalados".into())];
    for plan in &data.plans {
        let active = active_now == Some(plan.id);
        let mut detail = range(plan);
        if let Some(rates) = rate_text(&plan.rates, &data.screens) {
            detail += &format!(" · {rates}");
        }
        let mut controls = Vec::new();
        if !plan.drift.is_empty() {
            controls.push(
                // The name says which way the values go: from Winhance to Windows.
                Control::button("Repor no Windows", "\u{E90F}", Cmd::Repair(plan.id))
                    .named(format!(
                        "Repor no Windows os valores guardados do processador em {}",
                        plan.name
                    ))
                    .hint(REPAIR_HINT),
            );
        }
        let mut warnings = plan.drift.clone();
        let mode = data
            .mode
            .as_ref()
            .filter(|_| active && follows && early.is_none());
        if let Some(mode) = mode.filter(|mode| !mode.replaced(&plan.under_mode).is_empty()) {
            // One sentence and one button. The numbers are of no help here.
            if mode.saver {
                let text = "A Poupança de energia do Windows está ligada e limita este plano";
                warnings.push(text.into());
                controls.push(
                    Control::button("Desligar no Windows", "\u{E8A7}", Cmd::WindowsPower).named(
                        "Abrir as definições do Windows para desligar a Poupança de energia",
                    ),
                );
            } else {
                warnings.push("O modo de energia do Windows está a limitar este plano".into());
                controls.push(
                    Control::button("Corrigir", "", Cmd::Mode(mode::PLAN_VALUES))
                        .primary()
                        .named(format!("Usar os valores de {}", plan.name)),
                );
            }
        }
        if !active {
            controls.push(
                Control::button("Ativar", "", Cmd::Activate(plan.id))
                    .primary()
                    .named(format!("Ativar {}", plan.name)),
            );
        }
        controls.push(
            Control::button("Editar", "\u{E70F}", Cmd::Edit(plan.id))
                .named(format!("Editar os valores de {}", plan.name)),
        );
        controls.push(Control::icon(
            "\u{E712}",
            Tone::Plain,
            format!("Mais opções para {}", plan.name),
            Cmd::Manage(plan.id),
        ));
        items.push(Item::Card(Card {
            icon: "\u{EC4A}",
            symbol: Some(plan.symbol),
            title: plan.name.clone(),
            detail,
            pills: if active {
                vec![(Tone::Accent, "Plano ativo")]
            } else {
                vec![]
            },
            warning: warnings.join("\n"),
            controls,
        }));
    }
    if data.plans.is_empty() {
        items.push(Item::Empty(
            "O Windows não devolveu nenhum plano. Prima F5 para tentar de novo.".into(),
        ));
    }
    // With the mode at the plan there is nothing to choose here.
    if let Some(mode) = data.mode.as_ref().filter(|_| !follows) {
        items.extend(mode_card(mode, data, early.is_some()));
    }
    items.push(Item::Group("Comportamento".into()));
    if data.mode.is_some() {
        items.push(switch(
            "\u{EC48}",
            "Modo de energia do Windows igual ao plano",
            "Poupança usa a melhor eficiência, Equilibrado o modo equilibrado e Elevado o melhor desempenho",
            follows,
            Cmd::Preference(overlay::FOLLOWS),
        ));
    }
    items.push(switch(
        "\u{E72C}",
        "Manter os valores guardados",
        "Repõe os valores ao mudar de plano e protege os mínimos do processador e dos núcleos no plano ativo",
        data.prefs.enabled("ReapplySavedPowerValues"),
        Cmd::Preference("ReapplySavedPowerValues"),
    ));
    items.push(switch(
        "\u{E777}",
        "Repor o último plano ao iniciar sessão",
        "Ativa o último plano que escolheu entre os três atalhos do ícone",
        data.prefs.enabled("RestorePowerPlanOnLogon"),
        Cmd::Preference("RestorePowerPlanOnLogon"),
    ));
    items
}
/// The mode belongs to Windows and lies over the plan, so the page says when it
/// takes the place of values that the person chose.
fn mode_card(mode: &Mode, data: &Snapshot, changing: bool) -> [Item; 2] {
    let plan = data
        .active
        .filter(|_| !changing)
        .and_then(|id| data.plan(id));
    let lost = plan.map(|plan| (plan, mode.replaced(&plan.under_mode)));
    let mut controls = Vec::new();
    let mut warning = String::new();
    if let Some((plan, lost)) = lost.filter(|(_, lost)| !lost.is_empty()) {
        let who = if mode.saver {
            "A Poupança de energia do Windows está ligada e passa"
        } else {
            "Este modo está a passar"
        };
        warning = format!("{who} por cima de {}.\n{}", plan.name, lost.join("\n"));
        controls.push(if mode.saver {
            // Another mode would change nothing, so the page does not offer it.
            Control::button("Abrir no Windows", "\u{E8A7}", Cmd::WindowsPower)
                .named("Abrir as definições de energia do Windows")
        } else {
            Control::button("Usar os valores do plano", "", Cmd::Mode(mode::PLAN_VALUES))
                .primary()
                .named(format!(
                    "Usar os valores de {}, com o modo de energia Equilibrado",
                    plan.name
                ))
        });
    }
    controls.push(
        Control::combo(
            mode.name(),
            list_width(&[mode.name()], FIELD, 280),
            Cmd::PickMode,
        )
        .named(format!("Modo de energia do Windows: {}", mode.name())),
    );
    let detail = if mode.ac {
        "Com o carregador ligado. O Windows guarda outro modo para a bateria"
    } else {
        "Na bateria. O Windows guarda outro modo para o carregador"
    };
    [
        Item::Group("Windows".into()),
        Item::Card(Card {
            icon: "\u{EC48}",
            title: "Modo de energia do Windows".into(),
            detail: detail.into(),
            warning,
            controls,
            ..Default::default()
        }),
    ]
}
fn switch(icon: &'static str, title: &str, detail: &str, on: bool, cmd: Cmd) -> Item {
    Item::Card(Card {
        icon,
        title: title.into(),
        detail: detail.into(),
        controls: vec![Control::toggle(on, title, cmd)],
        ..Default::default()
    })
}

/// True when both available sides have the suggested value.
fn matches(setting: &Setting, wanted: [Option<u32>; 2]) -> bool {
    [(setting.ac, wanted[0]), (setting.dc, wanted[1])]
        .iter()
        .all(|(now, wanted)| now.is_none() || now == wanted)
}

fn settings(
    data: &Snapshot,
    keep: impl Fn(&Entry) -> bool,
    saver: impl Fn(Part) -> bool,
) -> Vec<Item> {
    let Some(plan) = data.editing else {
        return vec![Item::Empty(
            "O Windows não devolveu o plano ativo. Prima F5 para tentar de novo.".into(),
        )];
    };
    let mut idle = 0;
    let mut cards: Vec<(&str, Card)> = Vec::new();
    let mut savers = Some([Part::Level, Part::Policy]);
    for entry in catalog::ordered() {
        // The energy saver comes first in the group that it belongs to.
        if entry.section() == BATTERY
            && let Some(parts) = savers.take()
        {
            let parts = parts.into_iter().filter(|part| saver(*part));
            let shown = parts.filter_map(|part| saver_card(plan, part, data));
            cards.extend(shown.map(|card| (BATTERY, card)));
        }
        if !keep(entry) {
            continue;
        }
        if entry.toggle {
            let state = data.system.iter().find(|state| state.id == entry.id);
            cards.extend(state.map(|state| (entry.section(), system_card(state, entry))));
            continue;
        }
        let Some(setting) = data.settings.iter().find(|s| s.id == entry.id) else {
            continue;
        };
        if data.self_driven && entry.section() == catalog::LOAD {
            idle += 1;
            if !idle_shown() {
                continue;
            }
        }
        cards.push((entry.section(), setting_card(plan, setting, entry, data)));
    }
    if idle > 0 {
        let text = if idle_shown() { "Esconder" } else { "Mostrar" };
        let button = Control::button(text, "", Cmd::ShowIdle)
            .named(format!("{text} as opções sem efeito neste processador"));
        let card = Card {
            icon: "\u{E946}",
            title: match idle {
                1 => "1 opção sem efeito neste processador".into(),
                n => format!("{n} opções sem efeito neste processador"),
            },
            detail: "Este processador escolhe a velocidade sozinho (HWP). Estas opções são para os que não o fazem".into(),
            controls: vec![button],
            ..Default::default()
        };
        // Before its options when they are shown, and at the end when they are not.
        let place = cards.iter().position(|(name, _)| *name == catalog::LOAD);
        cards.insert(place.unwrap_or(cards.len()), (catalog::LOAD, card));
    }
    grouped(
        cards.into_iter(),
        "Nenhuma definição corresponde à pesquisa. Prima Esc para a apagar.",
    )
}
const BATTERY: &str = "Bateria";
/// Windows keeps these by itself, so they have no advice and no saved value.
fn saver_card(plan: Guid, part: Part, data: &Snapshot) -> Option<Card> {
    if !data.battery {
        return None;
    }
    let values = [true, false].map(|ac| data.saver.value(part, ac));
    let shown: Vec<String> = values.iter().flatten().map(|n| part.label(*n)).collect();
    let words: Vec<&str> = shown.iter().map(String::as_str).collect();
    let width = list_width(&words, FIELD, 280);
    let sides = [(true, "Na corrente"), (false, "Na bateria")];
    let controls: Vec<Control> = sides
        .iter()
        .zip(values)
        .filter_map(|((ac, caption), value)| {
            let text = part.label(value?);
            let name = format!("{}, {}: {text}", part.title(), caption.to_lowercase());
            let control = Control::combo(text, width, Cmd::PickSaver(plan, part, *ac));
            Some(control.named(name).caption(caption))
        })
        .collect();
    let on = data.mode.as_ref().is_some_and(|mode| mode.saver);
    let on = on && part == Part::Level && data.active == Some(plan);
    (!controls.is_empty()).then(|| Card {
        icon: "\u{E83F}",
        title: part.title().into(),
        detail: part.detail().into(),
        pills: if on {
            vec![(Tone::Warn, "Ligada agora")]
        } else {
            vec![]
        },
        controls,
        ..Default::default()
    })
}

/// These options do not belong to a plan, so the card says so.
fn system_card(state: &system::State, entry: &'static Entry) -> Card {
    let now = Some(u32::from(state.on));
    let mut pills = vec![(Tone::Warn, "Todos os planos")];
    if state.blocked.is_none() {
        if entry.choice {
            pills.push((Tone::Accent, "Preferência"));
        } else if now == entry.recommended[0] {
            pills.push((Tone::Good, "Recomendado"));
        }
        if now == entry.default[0] {
            pills.push((Tone::Plain, "Predefinição"));
        }
    }
    let toggle = Control::toggle(state.on, &entry.title, Cmd::System(state.id, !state.on));
    let name = match state.blocked {
        Some(reason) => format!("{}. {reason}", toggle.name),
        None => format!("{}. Pede autorização de administrador", toggle.name),
    };
    Card {
        symbol: None,
        icon: entry.icon(),
        title: entry.title.clone(),
        detail: entry.detail.clone(),
        pills,
        warning: state.blocked.unwrap_or_default().into(),
        controls: vec![toggle.named(name).enabled(state.blocked.is_none())],
    }
}

fn setting_card(plan: Guid, setting: &Setting, entry: &'static Entry, data: &Snapshot) -> Card {
    let mut pills = Vec::new();
    let saving = data.plan(plan).is_some_and(|plan| plan.saving);
    let advised = !(saving && entry.for_performance());
    let recommended = advised && matches(setting, entry.recommended);
    // One list for all plans was wrong in up to 22 of 38 settings.
    let original = data.defaults.get(setting.id).copied().unwrap_or([None; 2]);
    let default = matches(setting, original);
    if entry.choice {
        pills.push((Tone::Accent, "Preferência"));
    }
    if recommended {
        pills.push((Tone::Good, "Recomendado"));
    }
    if default {
        pills.push((Tone::Plain, "Predefinição"));
    }
    if pills.is_empty() {
        pills.push((Tone::Plain, "Personalizado"));
    }
    let mut controls = Vec::new();
    for (glyph, tone, same, wanted, name) in [
        (
            "\u{E735}",
            Tone::Good,
            recommended,
            entry.recommended,
            "recomendado",
        ),
        ("\u{E7A7}", Tone::Plain, default, original, "predefinido"),
    ] {
        if tone == Tone::Good && !advised {
            continue;
        }
        let known = [(setting.ac, wanted[0]), (setting.dc, wanted[1])]
            .iter()
            .all(|(now, wanted)| now.is_none() || wanted.is_some());
        if known {
            let mut values = vec![setting.label(wanted[0].filter(|_| setting.ac.is_some()))];
            let dc = setting.label(wanted[1].filter(|_| setting.dc.is_some()));
            if setting.ac.is_none() || (setting.dc.is_some() && dc != values[0]) {
                values.push(dc);
            }
            controls.push(
                Control::icon(
                    glyph,
                    tone,
                    format!(
                        "{}: usar o valor {name}, {}",
                        entry.title,
                        values.join(" / ")
                    ),
                    Cmd::Suggested(plan, setting.id, wanted),
                )
                .enabled(!same),
            );
        }
    }
    // Both sides get the same width, wide enough for the longer value.
    let shown: Vec<String> = [true, false]
        .iter()
        .filter_map(|ac| setting.side(*ac))
        .map(|value| setting.label(Some(value)))
        .collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    let field = if setting.modes.is_empty() {
        FIELD
    } else {
        list_width(&shown, FIELD, 280)
    };
    for (ac, caption) in [(true, "Na corrente"), (false, "Na bateria")] {
        let Some(value) = setting.side(ac) else {
            continue;
        };
        let name = format!("{}, {}", entry.title, caption.to_lowercase());
        let control = if setting.modes.is_empty() {
            let max = power::limit(setting.id);
            Control::new(
                Kind::Number {
                    value,
                    max,
                    unit: setting.unit(),
                },
                "",
                FIELD,
                Cmd::Value(plan, setting.id, ac),
            )
            .named(format!("{name}, de 0 a {max} {}", setting.unit()))
        } else {
            let text = setting.label(Some(value));
            Control::combo(text.clone(), field, Cmd::Choose(plan, setting.id, ac))
                .named(format!("{name}: {text}"))
        };
        controls.push(if data.battery {
            control.caption(caption)
        } else {
            control
        });
    }
    Card {
        symbol: None,
        icon: entry.icon(),
        title: entry.title.clone(),
        detail: entry.detail.clone(),
        pills,
        warning: difference(setting, &data.saved)
            .map(|text| sentence(&text))
            .unwrap_or_default(),
        controls,
    }
}

fn screens(data: &Snapshot) -> Vec<Item> {
    let mut items = Vec::new();
    for screen in &data.screens {
        items.push(Item::Group(screen.name.clone()));
        items.push(Item::Card(Card {
            icon: "\u{E7F4}",
            title: "Modo atual".into(),
            detail: format!(
                "{} × {} píxeis a {} Hz",
                screen.size.0, screen.size.1, screen.hertz
            ),
            ..Default::default()
        }));
        for plan in &data.plans {
            let saved = plan
                .rates
                .iter()
                .find(|(id, _)| id.eq_ignore_ascii_case(&screen.id))
                .or(plan.rates.iter().find(|(id, _)| {
                    winhance_power::panel::replacement(id)
                        .is_some_and(|new| new.eq_ignore_ascii_case(&screen.id))
                }))
                .map(|rate| rate.1);
            let active = data.active == Some(plan.id);
            let text = saved.map_or("Escolher".into(), |hz| format!("{hz} Hz"));
            items.push(Item::Card(Card {
                icon: "\u{EC4A}",
                title: plan.name.clone(),
                detail: match (active, saved) {
                    (true, Some(_)) => "Uma nova escolha é aplicada de imediato",
                    (true, None) => "Sem frequência guardada. A escolha é aplicada de imediato",
                    (false, Some(_)) => "Aplicada quando este plano for ativado",
                    (false, None) => "Sem frequência guardada. O ecrã não muda com este plano",
                }
                .into(),
                pills: if active {
                    vec![(Tone::Accent, "Plano ativo")]
                } else {
                    vec![]
                },
                controls: vec![
                    Control::combo(text.clone(), 140, Cmd::Rate(plan.id, screen.id.clone()))
                        .named(format!("Frequência em {}: {text}", plan.name)),
                ],
                ..Default::default()
            }));
        }
    }
    if items.is_empty() {
        items.push(Item::Empty(
            "Não foi detetado um ecrã que se possa controlar em separado. Ecrãs duplicados e sessões remotas não aparecem aqui."
                .into(),
        ));
    }
    items
}

const LAST_KEY: [&str; keys::COUNT] = [
    "Última tecla recebida: F1",
    "Última tecla recebida: F2",
    "Última tecla recebida: F3",
    "Última tecla recebida: F4",
    "Última tecla recebida: F5",
    "Última tecla recebida: F6",
    "Última tecla recebida: F7",
    "Última tecla recebida: F8",
    "Última tecla recebida: F9",
    "Última tecla recebida: F10",
    "Última tecla recebida: F11",
    "Última tecla recebida: F12",
];
fn function_keys(data: &Snapshot) -> Vec<Item> {
    let config = keys::Config::read(&data.prefs.data);
    let tray = unsafe { FindWindowW(w!("WinhanceRustResidentV1"), std::ptr::null()) };
    let (tone, state) = match keys::last(tray) {
        _ if tray.is_null() => (Tone::Warn, "Ícone fechado"),
        Some(index) => (Tone::Good, LAST_KEY[index]),
        None => (Tone::Plain, "Nenhuma tecla recebida ainda"),
    };
    let row = |(index, action): (usize, &Option<keys::Action>)| {
        let key = keys::name(index);
        let text = match action {
            Some(action) => action.label(),
            None => format!("Tecla original ({key})"),
        };
        let glyph = action.as_ref().map_or("\u{E765}", keys::Action::glyph);
        let control = Control::combo(text.clone(), 0, Cmd::Key(index))
            .named(format!("Tecla {key}: {text}"))
            .glyph(glyph)
            .enabled(config.enabled);
        (key, control)
    };
    vec![
        switch(
            "\u{E765}",
            "Usar as teclas escolhidas",
            "Com Ctrl, Alt, Shift ou Windows, as teclas continuam a fazer o mesmo de sempre, como Alt+F4",
            config.enabled,
            Cmd::KeysToggle,
        ),
        Item::Group("Teclas F1 a F12".into()),
        Item::Keys(config.keys.iter().enumerate().map(row).collect()),
        Item::Group("Todas de uma vez".into()),
        Item::Card(Card {
            icon: "\u{E7F8}",
            title: "Disposição de portátil".into(),
            detail: "Ecrã, som, captura, tecla Windows, painel tátil e Claude. As outras ficam com a função normal"
                .into(),
            controls: vec![
                Control::button("Usar sugestão", "\u{E73E}", Cmd::KeysAll(true)),
                Control::button("Repor originais", "\u{E7A7}", Cmd::KeysAll(false)),
            ],
            ..Default::default()
        }),
        Item::Card(Card {
            icon: "\u{E946}",
            title: "Se uma tecla não responder".into(),
            pills: vec![(tone, state)],
            detail: "O ícone do Winhance junto ao relógio tem de estar aberto. Em alguns portáteis é preciso premir também Fn, ou trocar o modo das teclas com Fn+Esc"
                .into(),
            ..Default::default()
        }),
    ]
}
fn automation(data: &Snapshot) -> Vec<Item> {
    let rules = match &data.rules {
        Ok(rules) => rules.clone(),
        Err(error) => {
            return vec![Item::Empty(format!(
                "As regras guardadas não são válidas. {error}"
            ))];
        }
    };
    let Config {
        enabled,
        ac_plan,
        battery_plan,
        low_battery_percent,
        low_battery_plan,
        apps,
    } = &rules;
    let plan = |id: &Option<String>| data.plan_name(id.as_deref());
    let source = |icon, title: &str, detail: &str, id: &Option<String>, ac| {
        let text = plan(id).unwrap_or("Não mudar".into());
        Item::Card(Card {
            icon,
            title: title.into(),
            detail: detail.into(),
            controls: vec![
                Control::combo(text.clone(), 210, Cmd::RulePlan(Some(ac)))
                    .named(format!("{title}: {text}")),
            ],
            ..Default::default()
        })
    };
    let mut items = vec![
        switch(
            "\u{E945}",
            "Mudar de plano automaticamente",
            "As regras abaixo só atuam com esta opção ligada. Uma escolha manual mantém-se até ao evento seguinte",
            *enabled,
            Cmd::Rule(Change::Toggle),
        ),
        Item::Group("Alimentação".into()),
        source(
            "\u{E83E}",
            "Com o carregador",
            "Plano a ativar quando liga o carregador",
            ac_plan,
            true,
        ),
        source(
            "\u{E83F}",
            "Na bateria",
            "Plano a ativar quando desliga o carregador",
            battery_plan,
            false,
        ),
    ];
    let low = plan(low_battery_plan);
    let mut controls = Vec::new();
    if low.is_some() {
        let level = format!("Até {}%", low_battery_percent.unwrap_or(20));
        controls.push(
            Control::combo(level.clone(), 104, Cmd::RuleLevel)
                .named(format!("Nível de bateria fraca: {level}")),
        );
    }
    let text = low.unwrap_or("Não mudar".into());
    controls.push(
        Control::combo(text.clone(), 210, Cmd::RulePlan(None))
            .named(format!("Bateria fraca: {text}")),
    );
    items.push(Item::Card(Card {
        icon: "\u{E851}",
        title: "Bateria fraca".into(),
        detail: "Tem prioridade sobre as aplicações e termina ao ligar o carregador".into(),
        controls,
        ..Default::default()
    }));
    items.push(Item::Group("Jogos e aplicações".into()));
    for (index, app) in apps.iter().enumerate() {
        let name = file_name(&app.path);
        let text = plan(&Some(app.plan.clone())).unwrap_or_default();
        let mut controls = vec![
            Control::combo(text.clone(), 210, Cmd::RuleApp(index)).named(format!("{name}: {text}")),
        ];
        if index > 0 {
            controls.push(Control::icon(
                "\u{E74A}",
                Tone::Plain,
                format!("Dar prioridade a {name}"),
                Cmd::Rule(Change::First(index)),
            ));
        }
        controls.push(Control::icon(
            "\u{E74D}",
            Tone::Bad,
            format!("Remover {name}"),
            Cmd::Rule(Change::Remove(index)),
        ));
        items.push(Item::Card(Card {
            icon: "\u{E7FC}",
            title: name.into(),
            detail: app.path.clone(),
            controls,
            ..Default::default()
        }));
    }
    items.push(Item::Card(Card {
        icon: "\u{E710}",
        title: "Adicionar jogo ou aplicação".into(),
        detail:
            "O plano anterior volta quando a aplicação fecha. A primeira da lista tem prioridade"
                .into(),
        controls: vec![
            Control::button("Aplicação aberta", "\u{E8A7}", Cmd::AddOpen),
            Control::button("Ficheiro .exe", "\u{E8E5}", Cmd::AddFile),
        ],
        ..Default::default()
    }));
    items
}

fn preferences(data: &Snapshot, light: bool) -> Vec<Item> {
    let theme = if light { "Claro" } else { "Escuro" };
    let (startup, detail) = match options::startup() {
        Ok(options::Startup::On) => (true, "O ícone junto ao relógio abre com o Windows"),
        Ok(options::Startup::Other) => (
            false,
            "Está registada outra versão. Ligue para passar a usar esta",
        ),
        Ok(options::Startup::Off) => (false, "O ícone junto ao relógio não abre com o Windows"),
        Err(_) => (false, "Não foi possível ler o registo de arranque"),
    };
    let mut items = vec![
        Item::Group("Geral".into()),
        Item::Card(Card {
            icon: "\u{E790}",
            title: "Tema".into(),
            detail: "Cores da janela do Winhance".into(),
            controls: vec![Control::combo(theme, 160, Cmd::Theme).named(format!("Tema: {theme}"))],
            ..Default::default()
        }),
        switch(
            "\u{E7E8}",
            "Iniciar com o Windows",
            detail,
            startup,
            Cmd::Startup,
        ),
        Item::Group("Atalhos do ícone junto ao relógio".into()),
    ];
    for slot in 0..3 {
        let id = data.prefs.data["TrayPowerPlanGuids"][slot].as_str();
        let text = data.plan_name(id).unwrap_or("Escolher um plano".into());
        items.push(Item::Card(Card {
            icon: "\u{E840}",
            title: format!("Atalho {}", slot + 1),
            detail: "Aparece no menu do botão direito do ícone".into(),
            controls: vec![
                Control::combo(text.clone(), 240, Cmd::Slot(slot))
                    .named(format!("Atalho {}: {text}", slot + 1)),
            ],
            ..Default::default()
        }));
    }
    items.push(Item::Group("Cópias dos perfis de energia".into()));
    for (icon, title, detail, button, cmd) in [
        (
            "\u{E74E}",
            "Exportar",
            "Guarda os valores e as frequências de todos os planos num ficheiro",
            "Exportar…",
            Cmd::Export(None),
        ),
        (
            "\u{E8B7}",
            "Cópia para outro PC",
            "Inclui perfis, atalhos do ícone, teclas e automação. Pode conter caminhos de aplicações",
            "Criar cópia…",
            Cmd::PortableBackup,
        ),
        (
            "\u{E8E5}",
            "Importar",
            "Associe os planos em falta aos deste PC e confirme os perfis a substituir",
            "Importar…",
            Cmd::Import,
        ),
        (
            "\u{E777}",
            "Recuperar uma cópia local",
            "O Winhance guarda uma cópia por cada dia com alterações, até 7, e outra antes de cada gravação",
            "Recuperar…",
            Cmd::Recover,
        ),
    ] {
        items.push(Item::Card(Card {
            icon,
            title: title.into(),
            detail: detail.into(),
            controls: vec![Control::button(button, "", cmd).at_least(112)],
            ..Default::default()
        }));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saver::Saver;
    use serde_json::{Value, json};
    fn sample() -> Snapshot {
        Snapshot::capture(None, None)
    }
    fn cards(items: &[Item]) -> Vec<&Card> {
        items
            .iter()
            .filter_map(|item| match item {
                Item::Card(card) => Some(card),
                _ => None,
            })
            .collect()
    }

    /// The switch for the hidden settings is one for the whole program.
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn every_supported_setting_is_on_exactly_one_page() {
        let _alone = ALONE.lock();
        let mut data = sample();
        let count = |data: &Snapshot| {
            let energy = content(Page::Energy, data, false);
            let cpu = content(Page::Processor, data, false);
            for card in cards(&energy).into_iter().chain(cards(&cpu)) {
                assert!(!card.controls.is_empty() && !card.detail.is_empty());
            }
            cards(&energy).len() + cards(&cpu).len()
        };
        data.battery = false;
        data.self_driven = false;
        let all = data.settings.len() + data.system.len();
        assert_eq!(count(&data), all);
        assert!(all > 20, "{all}");
        // The two of the energy saver come on top, where there is a battery.
        data.battery = true;
        data.saver = Saver::sample();
        assert_eq!(count(&data), all + 2);
        // One card stands for the settings without effect, until they are wanted.
        data.self_driven = true;
        let load = |s: &&Setting| catalog::find(s.id).unwrap().section() == catalog::LOAD;
        let idle = data.settings.iter().filter(load).count();
        assert!(idle > 1);
        assert_eq!(count(&data), all + 2 - idle + 1);
        show_idle(true);
        assert_eq!(count(&data), all + 2 + 1);
        show_idle(false);
    }
    fn titles(items: &[Item]) -> Vec<&str> {
        let group = |item| match item {
            &Item::Group(ref name) => Some(name.as_str()),
            _ => None,
        };
        items.iter().filter_map(group).collect()
    }
    #[test]
    fn the_search_finds_the_same_from_every_page() {
        let _alone = ALONE.lock();
        let mut data = sample();
        data.battery = true;
        data.saver = Saver::sample();
        data.prefs.data = json!({});
        let mut app = view(data);
        for text in [
            "hibernar",
            "miniaturas",
            "F4",
            "NÚCLEOS",
            "poupança bateria",
        ] {
            app.search = text.into();
            let mut counts = Vec::new();
            for page in PAGES.into_iter().filter(|page| *page != Page::Apps) {
                app.page = page;
                let items = build(&app);
                let keys: usize = items
                    .iter()
                    .map(|item| match item {
                        Item::Keys(keys) => keys.len(),
                        _ => 0,
                    })
                    .sum();
                counts.push(cards(&items).len() + keys);
                // What is on another page says so.
                let names = PAGES.map(Page::name);
                let away =
                    |title: &&&str| names.iter().any(|n| title.starts_with(&format!("{n} · ")));
                let titles = titles(&items);
                let first_away = titles.iter().position(|t| away(&t)).unwrap_or(titles.len());
                assert!(titles[first_away..].iter().all(|t| away(&t)), "{titles:?}");
                assert!(
                    !titles
                        .iter()
                        .any(|t| t.starts_with(&format!("{} · ", page.name())))
                );
            }
            assert!(counts[0] > 0, "{text}");
            assert!(counts.iter().all(|n| *n == counts[0]), "{text} {counts:?}");
        }
        app.search = "zzz".into();
        assert!(matches!(build(&app).as_slice(), [Item::Empty(_)]));
    }
    #[test]
    fn a_search_means_words_first_and_parts_of_them_only_without_any() {
        let hits = |text: &str, inside: bool, other: &str| Find::new(text, inside).hits(&[other]);
        assert!(hits("tema", false, "Tema do Windows") && !hits("tema", false, "Sistema"));
        assert!(hits("tema", true, "Sistema"));
        assert!(hits("ecra desligar", false, "Desligar o ecrã"), "any order");
        assert!(!hits("ecra disco", false, "Desligar o ecrã"), "every word");
        assert!(hits("drive", false, "Remover o OneDrive") && hits("onedrive", false, "OneDrive"));
        assert!(hits("wi-fi", false, "Sensor de Wi-Fi") && hits("fi", false, "Wi-Fi"));
        let mut app = view(sample());
        app.page = Page::Customize;
        app.search = "tema".into();
        let items = build(&app);
        assert!(!cards(&items).is_empty());
        let find = Find::new("tema", false);
        for card in cards(&items) {
            // The group can be the reason, so only what names a system alone is wrong.
            let sure = find.hits(&[&card.title, &card.detail]);
            assert!(
                sure || !plain(&card.title).contains("sistema"),
                "{}",
                card.title
            );
        }
        // The option is only there on a PC that has OneDrive.
        app.search = "drive".into();
        let found = build(&app);
        let found = cards(&found).iter().any(|c| c.title.contains("OneDrive"));
        let mut options = tweaks::all().iter();
        assert_eq!(found, options.any(|t| t.title.contains("OneDrive")));
    }
    #[test]
    fn a_plan_counts_as_active_while_its_values_are_checked() {
        let data = sample();
        let Some(next) = data
            .plans
            .iter()
            .map(|p| p.id)
            .find(|id| Some(*id) != data.active)
        else {
            return;
        };
        let active = |early: Option<Guid>| -> Vec<String> {
            let items = plans(&data, early);
            let marked = |c: &&&Card| c.pills.contains(&(Tone::Accent, "Plano ativo"));
            cards(&items)
                .iter()
                .filter(marked)
                .map(|c| c.title.clone())
                .collect()
        };
        let name = |id: Guid| data.plan(id).unwrap().name.clone();
        assert_eq!(active(None), [name(data.active.unwrap())]);
        assert_eq!(active(Some(next)), [name(next)]);
    }

    #[test]
    fn lists_grow_with_their_longest_value_within_limits() {
        assert_eq!(list_width(&["Nunca"], 190, 270), 190);
        let long = "Uma escolha com um nome comprido demais para a sua lista";
        assert_eq!(list_width(&["Nunca", long], 190, 270), 270);
        let middle = list_width(&["Eficiente agressivo no garantido"], 190, 270);
        assert!((230..270).contains(&middle), "{middle}");
    }
    #[test]
    fn texts_are_portuguese_of_portugal_in_sentence_case() {
        // extras/polish_rust_texts.py has to run after the lists are exported again.
        let mut texts: Vec<&str> = Vec::new();
        for tweak in tweaks::all() {
            texts.extend([&*tweak.title, &*tweak.detail, &*tweak.group]);
            texts.extend(tweak.names().map(|(_, name)| name));
        }
        for entry in catalog::all() {
            texts.extend([&*entry.title, &*entry.detail, &*entry.group]);
            texts.extend(entry.options.iter().map(|(_, name)| &**name));
        }
        let brazilian = ["xib", "Padrão", "ompartilh", "0ms", "1ms"];
        for text in &texts {
            assert!(!brazilian.iter().any(|word| text.contains(word)), "{text}");
        }
        for title in [
            "Disco rígido",
            "Menu de contexto",
            "Mostrar pasta Documentos",
        ] {
            assert!(texts.contains(&title), "{title}");
        }
    }
    #[test]
    fn the_two_short_lists_hold_exactly_the_options_that_differ() {
        let mut app = view(sample());
        (app.page, app.tab) = (Page::System, 0);
        let titles = |app: &App| -> Vec<String> {
            cards(&build(app)).iter().map(|c| c.title.clone()).collect()
        };
        let all = titles(&app);
        // One option with a recommendation and a different state to start with.
        let tweak = tweaks::all()
            .iter()
            .find(|t| {
                let both = t.recommended.is_some() && t.default.is_some();
                t.page == Place::Games && both && t.recommended != t.default
            })
            .expect("an option whose recommendation is not the default");
        let (wanted, start) = (tweak.recommended.unwrap(), tweak.default.unwrap());
        for (show, state, listed) in [
            (Show::Advice, start, true),
            (Show::Advice, wanted, false),
            (Show::Changed, wanted, true),
            (Show::Changed, start, false),
        ] {
            app.data.tweaks.pretend(&tweak.id, state);
            app.show = show;
            let short = titles(&app);
            assert_eq!(short.contains(&tweak.title), listed, "{show:?} {state}");
            assert!(short.iter().all(|title| all.contains(title)));
            let pill = if show == Show::Advice {
                "Recomendado"
            } else {
                "Predefinição"
            };
            for card in cards(&build(&app)) {
                assert!(
                    !card.pills.iter().any(|(_, text)| *text == pill),
                    "{}",
                    card.title
                );
            }
        }
        // The choice also narrows a search, and an empty list says why.
        app.search = tweak.title.to_lowercase();
        assert!(titles(&app).is_empty());
        app.search.clear();
        app.data.tweaks = Default::default();
        assert!(matches!(build(&app).as_slice(), [Item::Empty(text)] if text.contains("alterada")));
    }
    #[test]
    fn the_default_is_the_one_of_windows_for_this_plan() {
        let mut data = sample();
        let plan = data.editing.unwrap();
        let entry = catalog::find("power-button-action").unwrap();
        let setting = |value| Setting {
            id: &entry.id,
            title: &entry.title,
            ac: Some(value),
            dc: Some(value),
            modes: entry.options.clone(),
        };
        let look = |data: &Snapshot, value: u32| {
            let card = setting_card(plan, &setting(value), entry, data);
            let pill = card.pills.iter().any(|(_, text)| *text == "Predefinição");
            let arrow = card
                .controls
                .into_iter()
                .find(|c| c.name.contains("predefinido"));
            (pill, arrow)
        };
        // Windows starts with Suspender here. The list of the app said Encerrar.
        data.defaults.insert(&entry.id, [Some(1), Some(1)]);
        let (pill, arrow) = look(&data, 1);
        assert!(pill && !arrow.unwrap().enabled);
        let (pill, arrow) = look(&data, 3);
        let arrow = arrow.unwrap();
        assert!(!pill && arrow.enabled && arrow.name.contains("Suspender"));
        let wanted = Cmd::Suggested(plan, &entry.id, [Some(1), Some(1)]);
        assert_eq!(arrow.cmd, wanted);
        // Without an answer of Windows nothing is offered.
        data.defaults.clear();
        let (pill, arrow) = look(&data, 3);
        assert!(!pill && arrow.is_none());
    }
    #[test]
    fn a_saving_plan_gets_no_advice_for_speed() {
        let mut data = sample();
        let plan = data.editing.unwrap();
        let mut stars = |saving: bool| -> Vec<String> {
            for plan in &mut data.plans {
                plan.saving = saving;
            }
            let advice = |entry: &Entry, pills: &[(Tone, &str)], controls: &[Control]| {
                controls.iter().any(|c| c.name.contains("recomendado"))
                    || pills.contains(&(Tone::Good, "Recomendado")) && entry.for_performance()
            };
            data.settings
                .iter()
                .filter_map(|setting| {
                    let entry = catalog::find(setting.id)?;
                    let card = setting_card(plan, setting, entry, &data);
                    advice(entry, &card.pills, &card.controls).then(|| entry.id.clone())
                })
                .collect()
        };
        let (all, few) = (stars(false), stars(true));
        assert!(all.iter().any(|id| id == "processor-max-state"));
        assert!(few.iter().any(|id| id == "processor-min-state"));
        assert!(few.len() < all.len() && few.iter().all(|id| all.contains(id)));
        for id in &few {
            assert!(!catalog::find(id).unwrap().for_performance(), "{id}");
        }
    }
    #[test]
    fn every_choice_fits_in_its_list() {
        for (name, most) in tweaks::all()
            .iter()
            .filter(|tweak| !tweak.toggle)
            .flat_map(|tweak| tweak.names().map(|(_, name)| (name, 320)))
            .chain(
                catalog::all()
                    .iter()
                    .flat_map(|entry| entry.options.iter().map(|(_, name)| (&**name, 280))),
            )
        {
            let width = crate::theme::measure(name, 14, false, 4000, 96).0;
            assert!(width + 42 <= most, "{name}: {width}");
        }
    }
    #[test]
    fn the_plans_page_says_when_the_mode_of_windows_replaces_values() {
        let mut data = sample();
        // Only who keeps the mode apart from the plan sees its card.
        data.prefs.data[overlay::FOLLOWS] = json!(false);
        let card = |data: &Snapshot| {
            let items = plans(data, None);
            let mode = |card: &&&Card| card.title == "Modo de energia do Windows";
            cards(&items).iter().find(mode).map(|card| (*card).clone())
        };
        let Some(mode) = data.mode.as_mut() else {
            assert!(card(&data).is_none());
            return;
        };
        mode.pretend(mode::PLAN_VALUES);
        let quiet = card(&data).unwrap();
        assert!(quiet.warning.is_empty() && quiet.controls.len() == 1);
        assert_eq!(quiet.controls[0].cmd, Cmd::PickMode);
        assert_eq!(quiet.controls[0].text, "Equilibrado");
        // The offer is only made when it can be kept.
        let active = data.active.unwrap();
        let plan = data
            .plans
            .iter_mut()
            .find(|plan| plan.id == active)
            .unwrap();
        plan.under_mode = vec![Setting {
            id: "processor-min-state",
            title: "Mínimo",
            ac: Some(0),
            dc: Some(0),
            modes: vec![],
        }];
        for saver in [false, true] {
            data.mode.as_mut().unwrap().pretend_lost(saver);
            let card = card(&data).unwrap();
            assert!(card.warning.contains("o plano tem 0%, em uso está 5%"));
            assert_eq!(
                card.warning.contains("Poupança de energia do Windows"),
                saver
            );
            let has = |cmd: Cmd| card.controls.iter().any(|c| c.cmd == cmd);
            assert_eq!(has(Cmd::Mode(mode::PLAN_VALUES)), !saver);
            assert_eq!(has(Cmd::WindowsPower), saver);
        }
    }
    #[test]
    fn with_the_mode_at_the_plan_the_page_stays_simple() {
        let mut data = sample();
        data.prefs.data[overlay::FOLLOWS] = Value::Null;
        let Some(active) = data.active.filter(|_| data.mode.is_some()) else {
            return;
        };
        let plan = data
            .plans
            .iter_mut()
            .find(|plan| plan.id == active)
            .unwrap();
        let name = plan.name.clone();
        plan.drift.clear();
        plan.under_mode = vec![Setting {
            id: "processor-min-state",
            title: "Mínimo",
            ac: Some(0),
            dc: Some(0),
            modes: vec![],
        }];
        let look = |data: &Snapshot| {
            let items = plans(data, None);
            let find = |title: &str| {
                let hit = |card: &&&Card| card.title == title;
                cards(&items).iter().find(hit).map(|card| (*card).clone())
            };
            assert!(find("Modo de energia do Windows").is_none());
            assert!(find("Modo de energia do Windows igual ao plano").is_some());
            find(&name).unwrap()
        };
        data.mode.as_mut().unwrap().pretend(mode::PLAN_VALUES);
        assert!(look(&data).warning.is_empty());
        for (saver, cmd) in [
            (true, Cmd::WindowsPower),
            (false, Cmd::Mode(mode::PLAN_VALUES)),
        ] {
            data.mode.as_mut().unwrap().pretend_lost(saver);
            let card = look(&data);
            assert_eq!(card.warning.lines().count(), 1, "{}", card.warning);
            assert!(!card.warning.contains('%'));
            assert!(card.controls.iter().any(|c| c.cmd == cmd));
        }
        // While a plan is changing the old mode is no news.
        let items = plans(&data, Some(active));
        assert!(cards(&items).iter().all(|c| !c.warning.contains("limita")));
    }
    #[test]
    fn a_plan_that_windows_changed_says_which_way_the_repair_goes() {
        let mut data = sample();
        let line =
            "Estado mínimo do processador: o Windows tem 5% e o valor guardado é 0% (corrente)";
        data.plans[0].drift = vec![line.into()];
        let items = plans(&data, None);
        let card = cards(&items)[0];
        assert_eq!(card.warning, line);
        let repair = card
            .controls
            .iter()
            .find(|c| matches!(c.cmd, Cmd::Repair(_)))
            .unwrap();
        assert_eq!(repair.text, "Repor no Windows");
        assert!(repair.name.contains("no Windows os valores guardados"));
        assert!(repair.hint.contains("Escreve no Windows") && repair.hint.contains("não mudam"));
        // A plan without a difference has no such button.
        data.plans[0].drift.clear();
        let items = plans(&data, None);
        assert!(
            !cards(&items)[0]
                .controls
                .iter()
                .any(|c| matches!(c.cmd, Cmd::Repair(_)))
        );
        assert_eq!(sentence("o Windows tem 5%"), "O Windows tem 5%");
        assert_eq!(sentence(""), "");
    }
    #[test]
    fn every_control_has_a_spoken_name() {
        let mut data = sample();
        data.rules = Ok(Config {
            low_battery_plan: data.active.map(|id| id.to_string()),
            low_battery_percent: Some(20),
            apps: ["a.exe", "b.exe"]
                .map(|path| crate::automation::App {
                    path: path.into(),
                    plan: data.active.unwrap().to_string(),
                })
                .into(),
            ..Default::default()
        });
        let mut app = view(data);
        for page in PAGES {
            for tab in 0..page.tabs().len().max(1) {
                (app.page, app.tab) = (page, tab);
                let items = build(&app);
                assert!(!cards(&items).is_empty(), "{page:?} {tab}");
                for card in cards(&items) {
                    for control in &card.controls {
                        assert!(!control.name.is_empty(), "{page:?} {}", card.title);
                    }
                }
            }
        }
    }

    fn view(data: Snapshot) -> App {
        App {
            page: Page::Plans,
            light: false,
            search: String::new(),
            data,
            notice: None,
            undo: Vec::new(),
            job: None,
            early: None,
            tab: 0,
            filter: Filter::All,
            show: Show::All,
            groups: 0,
            read: std::time::Instant::now(),
            apps: Default::default(),
            explorer: false,
        }
    }
    #[test]
    fn every_option_and_app_is_on_exactly_one_tab() {
        let mut app = view(sample());
        let mut count = |page: Page| -> usize {
            let tabs = 0..page.tabs().len();
            tabs.map(|tab| {
                (app.page, app.tab) = (page, tab);
                cards(&build(&app)).len()
            })
            .sum()
        };
        let options = count(Page::Privacy) + count(Page::System) + count(Page::Customize);
        assert_eq!(options, tweaks::all().len());
        assert_eq!(count(Page::Apps), software::all().len());
    }
    #[test]
    fn search_ignores_accents_and_capitals() {
        assert_eq!(
            plain("ECRÃ, Suspensão e Câmara"),
            "ecra, suspensao e camara"
        );
        assert_eq!(plain("a\u{303}"), "a");
        let mut app = view(sample());
        let mut found = |page: Page, text: &str| {
            (app.page, app.search) = (page, text.into());
            cards(&build(&app)).len()
        };
        for (page, bare, full) in [
            (Page::Energy, "suspensao", "Suspensão"),
            (Page::System, "servico", "serviço"),
            (Page::Apps, "camara", "CÂMARA"),
        ] {
            let count = found(page, bare);
            assert!(count > 0, "{bare}");
            assert_eq!(count, found(page, full), "{bare}");
        }
    }
    #[test]
    fn different_frequencies_name_their_screen() {
        let screen = |id: &str, name: &str| Screen {
            id: id.into(),
            name: name.into(),
            size: (0, 0),
            hertz: 0,
            rates: vec![],
        };
        let screens = [screen("A", "Ecrã do portátil"), screen("B", "LG ULTRAGEAR")];
        let text = |rates: &[(&str, u32)]| {
            let rates: Vec<_> = rates.iter().map(|(id, hz)| (id.to_string(), *hz)).collect();
            rate_text(&rates, &screens)
        };
        assert_eq!(text(&[]), None);
        assert_eq!(text(&[("a", 144), ("b", 144)]).unwrap(), "Ecrã a 144 Hz");
        assert_eq!(
            text(&[("a", 60), ("b", 144)]).unwrap(),
            "Ecrã do portátil a 60 Hz · LG ULTRAGEAR a 144 Hz"
        );
        assert_eq!(
            text(&[("a", 60), ("gone", 144), ("gone too", 144)]).unwrap(),
            "Ecrã do portátil a 60 Hz · Outro ecrã a 144 Hz"
        );
    }
    #[test]
    fn search_covers_all_tabs_and_filters_apps() {
        let mut app = view(sample());
        app.page = Page::Apps;
        app.search = "notepad++".into();
        assert_eq!(cards(&build(&app)).len(), 1);
        app.page = Page::Customize;
        app.search = "ecrã de bloqueio".into();
        assert!(!cards(&build(&app)).is_empty());
    }

    #[test]
    fn suggested_values_ignore_a_missing_battery() {
        let mut setting = Setting {
            id: "processor-min-state",
            title: "CPU",
            ac: Some(100),
            dc: Some(0),
            modes: vec![],
        };
        assert!(!matches(&setting, [Some(100), Some(5)]));
        setting.dc = None;
        assert!(matches(&setting, [Some(100), Some(5)]));
    }
}
