use crate::preferences::Preferences;
use serde_json::{Value, json};
use std::path::Path;
use winhance_power::{Guid, active_scheme};

pub struct Edit {
    pub prefs: Preferences,
    original: Value,
}
impl Edit {
    pub fn open(path: &Path) -> Result<Self, String> {
        let prefs = Preferences::read(path).map_err(|e| e.to_string())?;
        if !prefs.data.is_object() {
            return Err("Preferências inválidas".into());
        }
        Ok(Self {
            original: prefs.data.clone(),
            prefs,
        })
    }
    pub fn profile(&mut self, key: &str, plan: Guid, default: Value) -> Result<&mut Value, String> {
        let map = self
            .prefs
            .data
            .as_object_mut()
            .unwrap()
            .entry(key)
            .or_insert(json!({}))
            .as_object_mut()
            .ok_or("Lista de perfis inválida")?;
        let mut ids = map.keys().filter(|k| k.parse::<Guid>() == Ok(plan));
        let id = ids.next().cloned().unwrap_or_else(|| plan.to_string());
        if ids.next().is_some() {
            return Err("Perfis duplicados".into());
        }
        Ok(map.entry(id).or_insert(default))
    }
    pub(crate) fn persist(&self, path: &Path, active: impl FnOnce() -> bool) -> Result<(), String> {
        self.prefs
            .write_checked(path, || {
                Preferences::read(path).is_ok_and(|p| p.data == self.original) && active()
            })
            .map_err(|e| {
                format!("Não foi possível guardar. Confirme o plano e as preferências. {e}")
            })
    }
    pub fn save(&self, path: &Path, plan: Guid) -> Result<(), String> {
        self.persist(path, || active_scheme() == Ok(plan))
    }
}
#[derive(Clone, Debug)]
pub struct Setting {
    pub id: &'static str,
    pub title: &'static str,
    pub ac: Option<u32>,
    pub dc: Option<u32>,
    /// Empty for settings edited as a number.
    pub modes: Vec<(u32, String)>,
}
impl Setting {
    pub fn unit(&self) -> &'static str {
        match crate::catalog::find(self.id).map(|entry| entry.unit.as_str()) {
            Some("Milliseconds") => "ms",
            _ => "%",
        }
    }
    pub fn label(&self, value: Option<u32>) -> String {
        let Some(n) = value else { return "—".into() };
        if self.modes.is_empty() {
            let space = if self.unit() == "%" { "" } else { " " };
            return format!("{n}{space}{}", self.unit());
        }
        self.modes
            .iter()
            .find(|m| m.0 == n)
            .map_or_else(|| format!("Personalizado ({n})"), |m| m.1.clone())
    }
    pub fn side(&self, ac: bool) -> Option<u32> {
        if ac { self.ac } else { self.dc }
    }
}

#[test]
fn labels_show_zero_and_unknown_values() {
    let mut s = Setting {
        id: "processor-min-state",
        title: "CPU",
        ac: Some(0),
        dc: None,
        modes: vec![],
    };
    assert_eq!(s.label(s.side(true)), "0%");
    assert_eq!(s.label(s.side(false)), "—");
    s.id = "usb-hub-selective-suspend-timeout";
    assert_eq!(s.label(Some(50)), "50 ms");
    s.modes = vec![(1, "Um".into())];
    assert_eq!(s.label(Some(7)), "Personalizado (7)");
}
