//! Content of each page, in the order and groups of the original Winhance.
use crate::actions::Cmd;
use crate::automation::{Config, file_name};
use crate::catalog::{self, Entry};
use crate::editor::Setting;
use crate::model::{Plan, Snapshot, difference};
use crate::rules::Change;
use crate::theme::Tone;
use crate::ui::{Card, Control, Item, Kind};
use crate::{options, power, system};
use winhance_power::Guid;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Plans,
    Energy,
    Processor,
    Screens,
    Automation,
    Settings,
}
pub const PAGES: [Page; 6] = [
    Page::Plans,
    Page::Energy,
    Page::Processor,
    Page::Screens,
    Page::Automation,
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
            Self::Settings => "Definições",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Plans => "Planos de energia",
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
            Self::Settings => "Aspeto, arranque, atalhos do ícone e cópias",
        }
    }
    /// Pages without commands start right below the title.
    pub fn has_commands(self) -> bool {
        self.per_plan() || self == Self::Plans
    }
    /// These pages show the values of one chosen plan.
    pub fn per_plan(self) -> bool {
        matches!(self, Self::Energy | Self::Processor)
    }
}

/// Every value field has the same width, so the two columns line up on all cards.
const FIELD: i32 = 190;

pub fn build(page: Page, data: &Snapshot, search: &str, light: bool) -> Vec<Item> {
    let search = search.trim().to_lowercase();
    if page.per_plan() && !search.is_empty() {
        return settings(data, |entry| {
            [&entry.title, &entry.detail, &entry.group]
                .iter()
                .any(|text| text.to_lowercase().contains(&search))
        });
    }
    match page {
        Page::Plans => plans(data),
        Page::Energy => settings(data, |entry| !entry.processor()),
        Page::Processor => settings(data, Entry::processor),
        Page::Screens => screens(data),
        Page::Automation => automation(data),
        Page::Settings => preferences(data, light),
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

fn plans(data: &Snapshot) -> Vec<Item> {
    let mut items = vec![Item::Group("Planos instalados".into())];
    for plan in &data.plans {
        let active = data.active == Some(plan.id);
        let mut detail = range(plan);
        let mut rates: Vec<_> = plan.rates.iter().map(|rate| rate.1).collect();
        rates.sort_unstable();
        rates.dedup();
        if !rates.is_empty() {
            let rates: Vec<_> = rates.iter().map(|hz| format!("{hz} Hz")).collect();
            detail += &format!(" · Ecrã a {}", rates.join(" e "));
        }
        let mut controls = Vec::new();
        if !plan.drift.is_empty() {
            controls.push(
                Control::button("Reparar", "\u{E90F}", Cmd::Repair(plan.id))
                    .named(format!("Reparar o processador em {}", plan.name)),
            );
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
            icon: if active { "\u{E73E}" } else { "\u{EC4A}" },
            title: plan.name.clone(),
            detail,
            pills: if active {
                vec![(Tone::Accent, "Plano ativo")]
            } else {
                vec![]
            },
            warning: if plan.drift.is_empty() {
                String::new()
            } else {
                format!("Diferente do guardado: {}", plan.drift.join(", "))
            },
            controls,
        }));
    }
    if data.plans.is_empty() {
        items.push(Item::Empty(
            "O Windows não devolveu nenhum plano. Prima F5 para tentar de novo.".into(),
        ));
    }
    items.push(Item::Group("Comportamento".into()));
    items.push(switch(
        "\u{E72C}",
        "Manter os valores guardados",
        "Volta a aplicar os valores guardados ao mudar de plano e corrige o processador se algo os alterar",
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

fn settings(data: &Snapshot, keep: impl Fn(&Entry) -> bool) -> Vec<Item> {
    let Some(plan) = data.editing else {
        return vec![Item::Empty(
            "O Windows não devolveu o plano ativo. Prima F5 para tentar de novo.".into(),
        )];
    };
    // Groups keep the position of their first setting.
    let mut groups: Vec<(&str, Vec<Item>)> = Vec::new();
    for entry in catalog::all().iter().filter(|entry| keep(entry)) {
        let card = if entry.toggle {
            let state = data.system.iter().find(|state| state.id == entry.id);
            state.map(|state| system_card(state, entry))
        } else {
            let setting = data.settings.iter().find(|s| s.id == entry.id);
            setting.map(|setting| setting_card(plan, setting, entry, data))
        };
        let Some(card) = card.map(Item::Card) else {
            continue;
        };
        match groups.iter_mut().find(|(name, _)| *name == entry.section()) {
            Some((_, cards)) => cards.push(card),
            None => groups.push((entry.section(), vec![card])),
        }
    }
    if groups.is_empty() {
        return vec![Item::Empty(
            "Nenhuma definição corresponde à pesquisa.".into(),
        )];
    }
    groups
        .into_iter()
        .flat_map(|(name, cards)| std::iter::once(Item::Group(name.into())).chain(cards))
        .collect()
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
    let recommended = matches(setting, entry.recommended);
    let default = matches(setting, entry.default);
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
        (
            "\u{E7A7}",
            Tone::Plain,
            default,
            entry.default,
            "predefinido",
        ),
    ] {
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
            Control::combo(text.clone(), FIELD, Cmd::Choose(plan, setting.id, ac))
                .named(format!("{name}: {text}"))
        };
        controls.push(if data.battery {
            control.caption(caption)
        } else {
            control
        });
    }
    Card {
        icon: entry.icon(),
        title: entry.title.clone(),
        detail: entry.detail.clone(),
        pills,
        warning: difference(setting, &data.saved)
            .map(|old| format!("O Windows alterou este valor. Guardado: {old}"))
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
            "\u{E8E5}",
            "Importar",
            "Substitui os perfis incluídos no ficheiro. As outras preferências mantêm-se",
            "Importar…",
            Cmd::Import,
        ),
        (
            "\u{E777}",
            "Recuperar a última cópia local",
            "Usa a cópia que o Winhance faz antes de cada gravação",
            "Recuperar…",
            Cmd::Recover,
        ),
    ] {
        items.push(Item::Card(Card {
            icon,
            title: title.into(),
            detail: detail.into(),
            controls: vec![Control::button(button, "", cmd)],
            ..Default::default()
        }));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn every_supported_setting_is_on_exactly_one_page() {
        let data = sample();
        let energy = build(Page::Energy, &data, "", false);
        let cpu = build(Page::Processor, &data, "", false);
        let shown = cards(&energy).len() + cards(&cpu).len();
        assert_eq!(shown, data.settings.len() + data.system.len());
        assert!(shown > 20, "{shown}");
        for card in cards(&energy).into_iter().chain(cards(&cpu)) {
            assert!(!card.controls.is_empty() && !card.detail.is_empty());
        }
    }

    #[test]
    fn search_finds_text_across_both_pages() {
        let data = sample();
        for page in [Page::Energy, Page::Processor] {
            let found = build(page, &data, " NÚCLEOS ", false);
            assert_eq!(cards(&found).len(), 2);
        }
        let none = build(Page::Energy, &data, "zzz", false);
        assert!(matches!(none.as_slice(), [Item::Empty(_)]));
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
        for page in PAGES {
            for card in cards(&build(page, &data, "", true)) {
                for control in &card.controls {
                    assert!(!control.name.is_empty(), "{:?} {}", page, card.title);
                }
            }
        }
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
