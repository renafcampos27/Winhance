//! When Windows turns its energy saver on. These two settings belong to each plan
//! but are not part of the saved profiles: an earlier version refuses a profile
//! with a setting that it does not know. Windows keeps them itself.
use winhance_power::{Guid, values};

const GROUP: &str = "de830923-a562-41af-a086-e3a2c6bad2da";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// The battery level that turns it on.
    Level,
    Policy,
}
impl Part {
    fn setting(self) -> Guid {
        let id = match self {
            Self::Level => "e69653ca-cf7f-4f05-aa73-cb833fa90ad4",
            Self::Policy => "5c5bb349-ad29-4ee2-9d0b-2b25270f7a81",
        };
        id.parse().expect("a fixed identifier")
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Level => "Ligar a Poupança de energia do Windows",
            Self::Policy => "Política da Poupança de energia do Windows",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Self::Level => {
                "Enquanto está ligada, o Windows usa os seus próprios valores do processador em vez dos deste plano"
            }
            Self::Policy => {
                "Quem decide neste plano. Os nomes são os do Windows, e a Microsoft não explica o que muda em “Agressivo”"
            }
        }
    }
    /// The choices of a list, with the present value among them.
    pub fn choices(self, now: u32) -> Vec<(u32, String)> {
        let mut list: Vec<u32> = match self {
            Self::Level => vec![0, 10, 20, 30, 40, 50, 75, 100],
            Self::Policy => vec![0, 1],
        };
        if !list.contains(&now) {
            list.push(now);
            list.sort_unstable();
        }
        list.into_iter().map(|n| (n, self.label(n))).collect()
    }
    pub fn label(self, value: u32) -> String {
        match (self, value) {
            (Self::Level, 0) => "Nunca pelo nível".into(),
            (Self::Level, 100) => "Com qualquer nível".into(),
            (Self::Level, n) => format!("Bateria até {n}%"),
            (Self::Policy, 0) => "Utilizador".into(),
            (Self::Policy, 1) => "Agressivo".into(),
            (Self::Policy, n) => format!("Outra ({n})"),
        }
    }
}

/// Plugged in and on battery. None where this Windows does not have the setting.
#[derive(Clone, Default)]
pub struct Saver {
    level: [Option<u32>; 2],
    policy: [Option<u32>; 2],
}
impl Saver {
    pub fn read(plan: Guid) -> Self {
        let both = |part: Part| [true, false].map(|ac| read(plan, part, ac));
        Self {
            level: both(Part::Level),
            policy: both(Part::Policy),
        }
    }
    pub fn value(&self, part: Part, ac: bool) -> Option<u32> {
        let both = match part {
            Part::Level => self.level,
            Part::Policy => self.policy,
        };
        both[usize::from(!ac)]
    }
    #[cfg(test)]
    pub fn sample() -> Self {
        Self {
            level: [Some(0), Some(20)],
            policy: [Some(0), Some(1)],
        }
    }
}
fn read(plan: Guid, part: Part, ac: bool) -> Option<u32> {
    values::read(plan, GROUP.parse().ok()?, part.setting(), ac).ok()
}
/// Writes the value in the plan and reads it again. Puts the old one back if
/// Windows did not take it.
pub fn write(plan: Guid, part: Part, ac: bool, value: u32) -> Result<(), String> {
    let group: Guid = GROUP.parse()?;
    let old = read(plan, part, ac).ok_or("Este Windows não tem esta definição.")?;
    let code = values::write(plan, group, part.setting(), ac, value);
    if code == 0 && read(plan, part, ac) == Some(value) {
        return Ok(());
    }
    values::write(plan, group, part.setting(), ac, old);
    Err(format!(
        "O Windows não guardou “{}” · Windows {code}",
        part.title()
    ))
}

#[test]
fn every_value_of_the_energy_saver_has_a_name_and_stays_in_its_list() {
    for (part, values) in [
        (Part::Level, [0, 20, 35, 100]),
        (Part::Policy, [0, 1, 0, 1]),
    ] {
        for value in values {
            let list = part.choices(value);
            assert!(
                list.iter()
                    .any(|(n, name)| *n == value && *name == part.label(value))
            );
            assert!(list.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
        assert!(!part.title().is_empty() && !part.detail().is_empty());
    }
    let saver = Saver::sample();
    assert_eq!(saver.value(Part::Level, false), Some(20));
    assert_eq!(saver.value(Part::Policy, true), Some(0));
    assert_eq!(saver.value(Part::Policy, false), Some(1));
}
