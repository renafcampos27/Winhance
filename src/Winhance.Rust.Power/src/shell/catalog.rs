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

impl Entry {
    pub fn processor(&self) -> bool {
        self.id.starts_with("processor-")
            || matches!(
                self.id.as_str(),
                "system-cooling-policy" | "power-throttling"
            )
    }
    /// The processor page splits the original group into four readable parts.
    pub fn section(&self) -> &str {
        if !self.processor() {
            return &self.group;
        }
        match self.id.as_str() {
            "processor-min-state" | "processor-max-state" | "system-cooling-policy" => {
                "Velocidade e arrefecimento"
            }
            "processor-performance-boost-mode"
            | "processor-energy-performance-preference"
            | "power-throttling" => "Boost e eficiência",
            id if id.contains("core-parking") => "Estacionamento de núcleos",
            _ => "Reação à carga (processadores sem HWP)",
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
