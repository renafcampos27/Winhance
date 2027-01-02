//! Names, groups, options and suggested values taken from the original Winhance.
//! Regenerate catalog.json with extras/export_rust_power_catalog.py, then run
//! extras/polish_rust_texts.py for the wording.
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize)]
pub struct Entry {
    pub id: String,
    pub group: String,
    pub title: String,
    pub detail: String,
    pub unit: String,
    pub options: Vec<(u32, String)>,
    /// Plugged in, on battery.
    pub recommended: [Option<u32>; 2],
    /// Only used for the options of the whole PC. Windows says it for those of a plan.
    pub default: [Option<u32>; 2],
    pub choice: bool,
    pub battery: bool,
    /// An on or off option of the whole PC, see system.rs.
    pub toggle: bool,
}

pub fn all() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        serde_json::from_str(include_str!("catalog.json")).expect("embedded catalog")
    })
}
/// The settings that each plan keeps on its own.
pub fn per_plan() -> impl Iterator<Item = &'static Entry> {
    all().iter().filter(|entry| !entry.toggle)
}
pub fn find(id: &str) -> Option<&'static Entry> {
    all().iter().find(|entry| entry.id == id)
}

/// Only for processors that do not choose their speed by themselves.
pub const LOAD: &str = "Reação à carga (processadores sem HWP)";
const BUTTONS: &str = "Botões e menu Iniciar";
const MEDIA: &str = "Multimédia e Web";
/// The order of the parts of the Energia page. What people change most comes first.
const ORDER: [&str; 6] = [
    "Ecrã e disco",
    "Suspender e hibernar",
    BUTTONS,
    "Bateria",
    "Dispositivos",
    MEDIA,
];

/// Every entry in the order of the pages. The processor keeps the original order.
pub fn ordered() -> Vec<&'static Entry> {
    let mut entries: Vec<_> = all().iter().collect();
    entries.sort_by_key(|entry| {
        let part = ORDER.iter().position(|name| *name == entry.section());
        // The buttons of the PC come before the options of the Start menu.
        (part, entry.id.starts_with("start-power"))
    });
    entries
}

impl Entry {
    pub fn processor(&self) -> bool {
        self.id.starts_with("processor-")
            || matches!(
                self.id.as_str(),
                "system-cooling-policy" | "power-throttling"
            )
    }
    /// The original advice for this entry spends energy for speed, at least with
    /// the charger. That is no advice for a plan that saves energy.
    pub fn for_performance(&self) -> bool {
        (self.processor() && self.id != "processor-min-state")
            || self.recommended[0] != self.recommended[1]
            || self.id.contains("graphics")
            || self.id.contains("powerplay")
            || matches!(
                self.id.as_str(),
                "multimedia-video-playback-quality-bias" | "multimedia-when-playing-video"
            )
    }
    /// Both pages have a few readable parts instead of the many original groups,
    /// most of which had a single card.
    pub fn section(&self) -> &'static str {
        match self.id.as_str() {
            "power-display-timeout" | "power-harddisk-timeout" | "desktop-slideshow" => {
                "Ecrã e disco"
            }
            "power-button-action" | "sleep-button-action" | "lid-close-action" => BUTTONS,
            id if id.starts_with("start-power") => BUTTONS,
            id if id.contains("battery") => "Bateria",
            "power-sleep-timeout"
            | "power-wake-timers"
            | "power-hibernation-enable"
            | "power-hibernate-timeout"
            | "power-hybrid-sleep"
            | "power-fast-startup" => "Suspender e hibernar",
            id if id.starts_with("multimedia") => MEDIA,
            "internet-explorer-javascript-timer" => MEDIA,
            _ if !self.processor() => "Dispositivos",
            "processor-min-state" | "processor-max-state" | "system-cooling-policy" => {
                "Velocidade e arrefecimento"
            }
            "processor-performance-boost-mode"
            | "processor-energy-performance-preference"
            | "power-throttling" => "Boost e eficiência",
            id if id.contains("core-parking") => "Estacionamento de núcleos",
            _ => LOAD,
        }
    }
    pub fn icon(&self) -> &'static str {
        match self.id.as_str() {
            "power-display-timeout" => "\u{E7F4}",
            "power-harddisk-timeout" => "\u{EDA2}",
            "internet-explorer-javascript-timer" => "\u{E943}",
            "desktop-slideshow" => "\u{E91B}",
            "wireless-power-mode" => "\u{E701}",
            "power-sleep-timeout" | "sleep-button-action" => "\u{E708}",
            "power-wake-timers" => "\u{E823}",
            "power-hibernation-enable" => "\u{E74E}",
            "power-fast-startup" => "\u{E7E8}",
            "power-throttling" => "\u{E9F3}",
            "start-power-lock-option" => "\u{E72E}",
            id if id.starts_with("start-power") => "\u{E708}",
            "power-hibernate-timeout" => "\u{E81C}",
            "power-hybrid-sleep" => "\u{E945}",
            "power-button-action" => "\u{E7E8}",
            "lid-close-action" => "\u{E7F8}",
            "system-cooling-policy" => "\u{E9CA}",
            "processor-min-state" => "\u{EC48}",
            "processor-max-state" => "\u{EC4A}",
            "processor-performance-boost-mode" => "\u{E945}",
            "processor-energy-performance-preference" => "\u{E9E9}",
            "multimedia-when-sharing-media" => "\u{E72D}",
            id if id.starts_with("multimedia") => "\u{E714}",
            id if id.contains("notification") => "\u{EA8F}",
            id if id.contains("battery") => "\u{E83F}",
            id if id.starts_with("usb") => "\u{E88E}",
            id if id.contains("increase") => "\u{E74A}",
            id if id.contains("decrease") => "\u{E74B}",
            _ => "\u{E950}",
        }
    }
}

#[test]
fn the_energy_page_has_six_parts_and_loses_no_card() {
    let page: Vec<_> = ordered().into_iter().filter(|e| !e.processor()).collect();
    let mut parts: Vec<(&str, usize)> = Vec::new();
    for entry in &page {
        match parts.last_mut() {
            Some((name, cards)) if *name == entry.section() => *cards += 1,
            _ => parts.push((entry.section(), 1)),
        }
    }
    assert_eq!(
        parts.iter().map(|part| part.0).collect::<Vec<_>>(),
        ORDER,
        "one title for each part, in this order"
    );
    assert_eq!(
        parts.iter().map(|p| p.1).collect::<Vec<_>>(),
        [3, 6, 6, 7, 9, 4]
    );
    let known = all().iter().filter(|entry| !entry.processor()).count();
    assert_eq!(page.len(), known);
    let buttons: Vec<_> = page.iter().filter(|e| e.section() == BUTTONS).collect();
    assert!(
        buttons[..3]
            .iter()
            .all(|e| !e.id.starts_with("start-power"))
    );
}

#[test]
fn catalog_is_complete_and_has_no_repeated_entry() {
    let ids: std::collections::HashSet<_> = all().iter().map(|e| &e.id).collect();
    assert_eq!((ids.len(), per_plan().count()), (47, 41));
    for entry in all() {
        assert!(!entry.title.is_empty() && !entry.detail.is_empty());
        if entry.toggle {
            assert!(entry.options.is_empty() && entry.recommended[0] < Some(2));
            continue;
        }
        assert!(
            entry.options.is_empty() != entry.unit.is_empty(),
            "{}",
            entry.id
        );
        for value in entry.recommended.iter().chain(&entry.default).flatten() {
            assert!(
                entry.options.is_empty() || entry.options.iter().any(|o| o.0 == *value),
                "{} suggests {value}",
                entry.id
            );
        }
    }
}
