//! Rules for automatic plan changes. This file only decides; it never touches Windows.
use serde::{Deserialize, Serialize};
use std::path::Path;
use winhance_power::Guid;

pub const KEY: &str = "PowerAutomationV1";
/// Leaving the low battery rule needs a few extra points, so 20/21% cannot flap.
const MARGIN: u8 = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Config {
    pub enabled: bool,
    pub ac_plan: Option<String>,
    pub battery_plan: Option<String>,
    pub low_battery_percent: Option<u8>,
    pub low_battery_plan: Option<String>,
    /// The first running entry wins.
    pub apps: Vec<App>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct App {
    pub path: String,
    pub plan: String,
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

impl App {
    pub fn matches(&self, path: &str) -> bool {
        self.path.eq_ignore_ascii_case(path)
            // Store and self-updating apps move to a new folder with each version.
            || (file_name(&self.path).eq_ignore_ascii_case(file_name(path))
                && !Path::new(&self.path).exists())
    }
}

impl Config {
    pub fn read(data: &serde_json::Value) -> Result<Self, String> {
        let config = match data.get(KEY) {
            None | Some(serde_json::Value::Null) => return Ok(Self::default()),
            Some(value) if !value.is_object() => return Err("Formato inválido.".into()),
            Some(value) => Self::deserialize(value).map_err(|e| e.to_string())?,
        };
        let plans = [
            &config.ac_plan,
            &config.battery_plan,
            &config.low_battery_plan,
        ];
        for plan in plans
            .into_iter()
            .flatten()
            .chain(config.apps.iter().map(|app| &app.plan))
        {
            plan.parse::<Guid>()?;
        }
        if config.low_battery_percent.is_some_and(|n| n > 100) {
            return Err("Percentagem de bateria inválida.".into());
        }
        Ok(config)
    }

    fn source(&self, ac: bool) -> Option<Guid> {
        let plan = if ac {
            &self.ac_plan
        } else {
            &self.battery_plan
        };
        plan.as_ref()?.parse().ok()
    }
}

pub struct Inputs<'a> {
    pub ac: Option<bool>,
    pub percent: Option<u8>,
    pub running: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    LowBattery,
    App(String),
}

impl Reason {
    pub fn label(&self) -> &str {
        match self {
            Self::LowBattery => "Bateria fraca",
            Self::App(path) => file_name(path),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub plan: Guid,
    pub cause: String,
}

struct Temporary {
    reason: Reason,
    plan: Guid,
    previous: Guid,
}

#[derive(Default)]
pub struct Engine {
    ac: Option<bool>,
    low: bool,
    temporary: Option<Temporary>,
}

impl Engine {
    /// A changed configuration applies its charger rule once, like a new event.
    pub fn rearm(&mut self) {
        self.ac = None;
    }

    /// Why this plan is active, unless the user has chosen another one since.
    pub fn reason(&self, active: Guid) -> Option<&Reason> {
        self.temporary
            .as_ref()
            .filter(|t| t.plan == active)
            .map(|t| &t.reason)
    }

    fn wanted(&mut self, config: &Config, now: &Inputs) -> Option<(Reason, Guid)> {
        let plan = |text: &str| text.parse::<Guid>().ok();
        let low = config
            .low_battery_percent
            .zip(config.low_battery_plan.as_deref().and_then(plan));
        self.low = match (low, now.ac, now.percent) {
            (Some((limit, _)), Some(false), Some(percent)) => {
                percent <= limit.saturating_add(if self.low { MARGIN } else { 0 })
            }
            // Keep the last answer while Windows cannot report the battery.
            (Some(_), Some(false) | None, _) => self.low,
            _ => false,
        };
        if let (true, Some((_, plan))) = (self.low, low) {
            return Some((Reason::LowBattery, plan));
        }
        config.apps.iter().find_map(|app| {
            now.running
                .iter()
                .any(|path| app.matches(path))
                .then(|| Some((Reason::App(app.path.clone()), plan(&app.plan)?)))?
        })
    }

    /// Reacts to changes only. Repeating the same inputs never overrides the user.
    pub fn step(&mut self, config: &Config, now: &Inputs, active: Guid) -> Option<Move> {
        let edge = now.ac.filter(|ac| self.ac != Some(*ac));
        self.ac = edge.or(self.ac);
        let source = edge.and_then(|ac| {
            Some(Move {
                plan: config.source(ac)?,
                cause: if ac {
                    "carregador ligado".into()
                } else {
                    "a usar bateria".into()
                },
            })
        });
        let wanted = self.wanted(config, now);
        let next = match (self.temporary.take(), wanted) {
            (None, None) => source,
            (Some(old), None) if old.plan == active => source.or_else(|| {
                Some(Move {
                    plan: old.previous,
                    cause: match &old.reason {
                        Reason::LowBattery => "bateria recuperada, plano anterior".into(),
                        Reason::App(path) => format!("{} fechou, plano anterior", file_name(path)),
                    },
                })
            }),
            // The user picked another plan meanwhile. Leave that choice alone.
            (Some(_), None) => source,
            (old, Some((reason, plan))) => {
                let same = old
                    .as_ref()
                    .is_some_and(|t| t.reason == reason && t.plan == plan);
                let previous = match (&source, &old) {
                    (Some(source), _) => source.plan,
                    (None, Some(t)) if same || t.plan == active => t.previous,
                    _ => active,
                };
                let cause = match &reason {
                    Reason::LowBattery => {
                        format!("bateria fraca ({}%)", now.percent.unwrap_or_default())
                    }
                    Reason::App(path) => format!("{} abriu", file_name(path)),
                };
                self.temporary = Some(Temporary {
                    reason,
                    plan,
                    previous,
                });
                (!same).then_some(Move { plan, cause })
            }
        };
        next.filter(|next| next.plan != active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAVER: &str = "c51adc05-52c5-4ab1-ba65-74dde71bf717";
    const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
    const HIGH: &str = "9aee83ba-3a57-4b4c-840a-e0267f1c4a86";
    const GAME: &str = r"Z:\missing\Game.exe";

    fn id(text: &str) -> Guid {
        text.parse().unwrap()
    }

    /// Applies each decision like the resident does and keeps the active plan.
    struct Pc {
        engine: Engine,
        config: Config,
        active: Guid,
        running: Vec<String>,
    }
    impl Pc {
        fn new(config: Config, active: &str) -> Self {
            Self {
                engine: Engine::default(),
                config,
                active: id(active),
                running: vec![],
            }
        }
        fn at(&mut self, ac: bool, percent: u8) -> Option<String> {
            let inputs = Inputs {
                ac: Some(ac),
                percent: Some(percent),
                running: &self.running,
            };
            let next = self.engine.step(&self.config, &inputs, self.active)?;
            self.active = next.plan;
            Some(next.cause)
        }
    }
    fn games() -> Config {
        Config {
            enabled: true,
            apps: vec![App {
                path: GAME.into(),
                plan: HIGH.into(),
            }],
            ..Default::default()
        }
    }
    fn full() -> Config {
        Config {
            ac_plan: Some(BALANCED.into()),
            battery_plan: Some(SAVER.into()),
            low_battery_percent: Some(20),
            low_battery_plan: Some(SAVER.into()),
            ..games()
        }
    }

    #[test]
    fn charger_changes_the_plan_once_and_respects_a_manual_choice() {
        let mut pc = Pc::new(full(), BALANCED);
        assert_eq!(pc.at(true, 90), None);
        assert!(pc.at(false, 90).is_some());
        assert_eq!(pc.active, id(SAVER));
        pc.active = id(HIGH);
        for percent in [89, 80, 60] {
            assert_eq!(pc.at(false, percent), None);
        }
        assert_eq!(pc.active, id(HIGH));
        assert!(pc.at(true, 60).is_some());
        assert_eq!(pc.active, id(BALANCED));
    }

    #[test]
    fn game_restores_the_previous_plan() {
        let mut pc = Pc::new(games(), SAVER);
        pc.at(true, 90);
        pc.running.push(r"D:\other\game.EXE".into());
        assert_eq!(pc.at(true, 90).unwrap(), "Game.exe abriu");
        assert_eq!(pc.active, id(HIGH));
        assert_eq!(pc.at(true, 90), None);
        pc.running.clear();
        assert_eq!(pc.at(true, 90).unwrap(), "Game.exe fechou, plano anterior");
        assert_eq!(pc.active, id(SAVER));
    }

    #[test]
    fn manual_choice_during_a_game_is_kept_when_it_closes() {
        let mut pc = Pc::new(games(), SAVER);
        pc.running.push(GAME.into());
        pc.at(true, 90);
        pc.active = id(BALANCED);
        assert_eq!(pc.at(true, 90), None);
        assert_eq!(pc.engine.reason(pc.active), None);
        pc.running.clear();
        assert_eq!(pc.at(true, 90), None);
        assert_eq!(pc.active, id(BALANCED));
    }

    #[test]
    fn unplugging_during_a_game_waits_for_it_to_close() {
        let mut pc = Pc::new(full(), BALANCED);
        pc.at(true, 90);
        pc.running.push(GAME.into());
        pc.at(true, 90);
        assert_eq!(pc.at(false, 90), None);
        assert_eq!(pc.active, id(HIGH));
        pc.running.clear();
        pc.at(false, 90);
        assert_eq!(pc.active, id(SAVER));
    }

    #[test]
    fn low_battery_beats_the_game_and_does_not_flap() {
        let mut pc = Pc::new(games(), BALANCED);
        pc.config.low_battery_percent = Some(20);
        pc.config.low_battery_plan = Some(SAVER.into());
        pc.running.push(GAME.into());
        pc.at(false, 50);
        assert_eq!(pc.active, id(HIGH));
        assert_eq!(pc.at(false, 20).unwrap(), "bateria fraca (20%)");
        for percent in [21, 23, 20] {
            assert_eq!(pc.at(false, percent), None);
        }
        assert!(pc.at(true, 20).is_some());
        assert_eq!(pc.active, id(HIGH));
        pc.running.clear();
        pc.at(true, 22);
        assert_eq!(pc.active, id(BALANCED));
    }

    #[test]
    fn unknown_power_source_changes_nothing() {
        let mut pc = Pc::new(full(), HIGH);
        let inputs = Inputs {
            ac: None,
            percent: None,
            running: &[],
        };
        assert_eq!(pc.engine.step(&pc.config, &inputs, pc.active), None);
    }

    #[test]
    fn removing_the_rule_of_an_open_app_restores_the_plan() {
        let mut pc = Pc::new(games(), SAVER);
        pc.running.push(GAME.into());
        pc.at(true, 90);
        pc.config.apps.clear();
        pc.engine.rearm();
        pc.at(true, 90);
        assert_eq!(pc.active, id(SAVER));
    }

    #[test]
    fn config_is_off_by_default_and_roundtrips() {
        assert!(!Config::read(&serde_json::json!({})).unwrap().enabled);
        let data = serde_json::json!({KEY: serde_json::to_value(full()).unwrap()});
        assert_eq!(Config::read(&data).unwrap(), full());
        for bad in [
            serde_json::json!({KEY: {"Enabled": true, "AcPlan": "x"}}),
            serde_json::json!({KEY: {"LowBatteryPercent": 101}}),
            serde_json::json!({KEY: []}),
        ] {
            assert!(Config::read(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_existing_path_must_match_exactly() {
        let here = std::env::current_exe().unwrap();
        let app = App {
            path: here.to_str().unwrap().into(),
            plan: HIGH.into(),
        };
        assert!(app.matches(&app.path.to_uppercase()));
        assert!(!app.matches(&format!(r"Z:\other\{}", file_name(&app.path))));
    }
}
