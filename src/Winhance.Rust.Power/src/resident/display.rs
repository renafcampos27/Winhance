use crate::WorkStatus;
use crate::preferences::Preferences;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use windows_sys::Win32::Graphics::Gdi::*;
use winhance_power::display::{Screen, read_mode, same_format, screens};
use winhance_power::{Guid, active_scheme};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Refresh {
    monitor_id: String,
    hertz: u32,
}

fn resolve_entries(
    mut entries: Vec<Refresh>,
    connected: &[Screen],
    replacement: impl Fn(&str) -> Option<String>,
) -> Result<Vec<Refresh>, String> {
    let mut resolved = Vec::<Refresh>::new();
    let mut targets = HashMap::<String, (u32, bool)>::new();
    // A current choice always wins, regardless of the ordering in an old backup.
    entries.sort_by_key(|entry| unique_screen(connected, &entry.monitor_id).is_none());
    for mut entry in entries {
        if entry.monitor_id.trim().is_empty() || entry.hertz <= 1 {
            return Err("O perfil de ecrã guardado tem um valor inválido.".into());
        }
        let exact = unique_screen(connected, &entry.monitor_id).is_some();
        if !exact
            && let Some(id) = replacement(&entry.monitor_id)
            && let Some(screen) = unique_screen(connected, &id)
        {
            entry.monitor_id = screen.monitor.clone();
        }
        let key = entry.monitor_id.to_ascii_lowercase();
        if let Some(&(hz, previous_exact)) = targets.get(&key) {
            if previous_exact == exact && hz != entry.hertz {
                return Err(
                    "Há duas frequências guardadas para o mesmo ecrã. Escolha uma na página Ecrãs."
                        .into(),
                );
            }
            continue;
        } else {
            targets.insert(key, (entry.hertz, exact));
            resolved.push(entry);
        }
    }
    Ok(resolved)
}

pub fn apply_saved(path: &Path, plan: &str) -> Result<WorkStatus, String> {
    let plan = plan.parse()?;
    let prefs = Preferences::read(path).map_err(|error| error.to_string())?;
    let Some(entries) = prefs.by_plan("DisplayRefreshProfilesV1", plan) else {
        return Ok(WorkStatus::Done);
    };
    let entries = Vec::<Refresh>::deserialize(entries).map_err(|error| error.to_string())?;
    if entries.is_empty() {
        return Ok(WorkStatus::Done);
    }
    check_active(plan)?;
    let mut display = WindowsDisplay { plan };
    let connected = screens();
    let entries = resolve_entries(entries, &connected, winhance_power::panel::replacement)?;
    apply_connected(&mut display, &connected, &entries)
}

fn apply_connected(
    display: &mut impl DisplayIo,
    connected: &[Screen],
    entries: &[Refresh],
) -> Result<WorkStatus, String> {
    let mut errors = Vec::new();
    let mut matched = false;
    for entry in entries {
        display.require_plan()?;
        let Some(screen) = unique_screen(connected, &entry.monitor_id) else {
            continue;
        };
        matched = true;
        if let Err(error) = apply_rate(display, &entry.monitor_id, screen, entry.hertz) {
            errors.push(error);
        }
    }
    if !errors.is_empty() {
        Err(errors.join(" "))
    } else if matched {
        Ok(WorkStatus::Done)
    } else {
        Ok(WorkStatus::WaitingForDisplay)
    }
}

pub fn has_saved(path: &Path, plan: &str) -> bool {
    // On corrupt preferences let the operation report the read error.
    let Ok(plan) = plan.parse() else { return false };
    Preferences::read(path).map_or(true, |prefs| {
        prefs
            .by_plan("DisplayRefreshProfilesV1", plan)
            .is_some_and(|entries| entries.as_array().is_none_or(|array| !array.is_empty()))
    })
}

fn available_rates(screen: &Screen) -> impl Iterator<Item = u32> {
    (0..)
        .map_while(|index| read_mode(&screen.adapter, index))
        .filter(|mode| same_format(mode, &screen.mode))
        .map(|mode| mode.dmDisplayFrequency)
        .filter(|&hz| hz > 1)
}

fn check_active(plan: Guid) -> Result<(), String> {
    if active_scheme() == Ok(plan) {
        Ok(())
    } else {
        Err("O plano ativo mudou antes de aplicar a frequência.".into())
    }
}

fn unique_screen<'a>(screens: &'a [Screen], id: &str) -> Option<&'a Screen> {
    let mut matches = screens
        .iter()
        .filter(|screen| screen.monitor.eq_ignore_ascii_case(id));
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

fn matches(a: &DEVMODEW, b: &DEVMODEW) -> bool {
    let (a_layout, b_layout) = unsafe { (a.Anonymous1.Anonymous2, b.Anonymous1.Anonymous2) };
    same_format(a, b)
        && a.dmDisplayFrequency == b.dmDisplayFrequency
        && a_layout.dmDisplayFixedOutput == b_layout.dmDisplayFixedOutput
        && a_layout.dmPosition.x == b_layout.dmPosition.x
        && a_layout.dmPosition.y == b_layout.dmPosition.y
        && unsafe { a.Anonymous2.dmDisplayFlags == b.Anonymous2.dmDisplayFlags }
}

trait DisplayIo {
    fn current(&self, monitor: &str) -> Option<Screen>;
    fn supported(&self, current: &Screen, hertz: u32) -> bool;
    fn change(&mut self, display: &Screen, mode: &DEVMODEW, flags: CDS_TYPE) -> i32;
    fn require_plan(&self) -> Result<(), String>;
}

struct WindowsDisplay {
    plan: Guid,
}

impl DisplayIo for WindowsDisplay {
    fn current(&self, monitor: &str) -> Option<Screen> {
        unique_screen(&screens(), monitor).cloned()
    }

    fn supported(&self, current: &Screen, hertz: u32) -> bool {
        available_rates(current).any(|rate| rate == hertz)
    }

    fn change(&mut self, display: &Screen, mode: &DEVMODEW, flags: CDS_TYPE) -> i32 {
        winhance_power::display::change(&display.adapter, mode, flags)
    }

    fn require_plan(&self) -> Result<(), String> {
        check_active(self.plan)
    }
}

fn apply_rate(
    io: &mut impl DisplayIo,
    monitor: &str,
    before: &Screen,
    hertz: u32,
) -> Result<(), String> {
    if before.mode.dmDisplayFrequency == hertz {
        return Ok(());
    }
    if !io.supported(before, hertz) {
        return Err(format!(
            "{hertz} Hz não está disponível em {}×{}.",
            before.mode.dmPelsWidth, before.mode.dmPelsHeight
        ));
    }
    let mut requested = before.mode;
    requested.dmFields = DM_DISPLAYFREQUENCY;
    requested.dmDisplayFrequency = hertz;
    let tested = io.change(before, &requested, CDS_TEST);
    if tested != DISP_CHANGE_SUCCESSFUL {
        return Err(format!(
            "O Windows não aceitou {hertz} Hz neste ecrã (código {tested})."
        ));
    }
    io.require_plan()?;
    if !io.current(monitor).is_some_and(|screen| {
        screen.adapter == before.adapter && matches(&screen.mode, &before.mode)
    }) {
        return Err("O modo ou a ligação do ecrã mudou durante o teste.".into());
    }
    let code = io.change(before, &requested, CDS_UPDATEREGISTRY);
    let actual = io.current(monitor);
    if code == DISP_CHANGE_SUCCESSFUL
        && actual.as_ref().is_some_and(|screen| {
            screen.adapter == before.adapter && matches(&screen.mode, &requested)
        })
    {
        return Ok(());
    }
    // A disconnected screen must never cause us to write to another monitor.
    let restored = actual.is_some_and(|screen| {
        screen.adapter == before.adapter
            && (io.change(&screen, &before.mode, CDS_UPDATEREGISTRY) == DISP_CHANGE_SUCCESSFUL)
            && io.current(monitor).is_some_and(|current| {
                current.adapter == before.adapter && matches(&current.mode, &before.mode)
            })
    });
    let status = if restored {
        "O modo anterior foi reposto."
    } else {
        "Não foi possível confirmar o modo anterior."
    };
    Err(format!(
        "O Windows não confirmou {hertz} Hz (código {code}). {status}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(id: &str, hertz: u32) -> Refresh {
        Refresh {
            monitor_id: id.into(),
            hertz,
        }
    }

    #[test]
    fn resolves_legacy_panel_once_preserving_each_plan_and_exact_choices() {
        let screens = [fake().screen];
        let replacement = |_: &str| Some("monitor".to_owned());
        for hz in [60, 144] {
            let result = resolve_entries(vec![saved("old", hz)], &screens, replacement).unwrap();
            assert_eq!(result[0].monitor_id, "monitor");
            assert_eq!(result[0].hertz, hz);
        }
        for rows in [
            vec![saved("old", 144), saved("monitor", 144)],
            vec![saved("old", 60), saved("monitor", 144)],
            vec![saved("monitor", 144), saved("old", 60)],
        ] {
            let result = resolve_entries(rows, &screens, replacement).unwrap();
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].hertz, 144);
        }
        assert!(
            resolve_entries(
                vec![saved("old", 60), saved("older", 144)],
                &screens,
                replacement
            )
            .is_err()
        );
        let missing = resolve_entries(vec![saved("old", 60)], &[], replacement).unwrap();
        assert_eq!(missing[0].monitor_id, "old");
    }

    #[test]
    fn missing_screens_wait_quietly_without_rechecking_confirmed_screens() {
        let mut io = fake();
        let screens = [io.screen.clone()];
        let entries = [saved("unplugged", 60), saved("monitor", 144)];
        assert_eq!(
            apply_connected(&mut io, &[], &entries),
            Ok(WorkStatus::WaitingForDisplay)
        );
        assert_eq!(
            apply_connected(&mut io, &screens, &entries),
            Ok(WorkStatus::Done)
        );
        assert!(io.calls.is_empty());
        let unsupported = [saved("unplugged", 60), saved("monitor", 120)];
        assert!(apply_connected(&mut io, &screens, &unsupported).is_err());
        assert!(io.calls.is_empty());
    }

    struct FakeDisplay {
        screen: Screen,
        fail_test: bool,
        wrong_mode: bool,
        reconnect: bool,
        calls: Vec<(CDS_TYPE, u32)>,
    }

    impl DisplayIo for FakeDisplay {
        fn current(&self, _: &str) -> Option<Screen> {
            Some(self.screen.clone())
        }
        fn supported(&self, _: &Screen, hertz: u32) -> bool {
            hertz == 60
        }
        fn change(&mut self, _: &Screen, mode: &DEVMODEW, flags: CDS_TYPE) -> i32 {
            self.calls.push((flags, mode.dmDisplayFrequency));
            if flags == CDS_TEST {
                return if self.fail_test {
                    DISP_CHANGE_BADMODE
                } else {
                    DISP_CHANGE_SUCCESSFUL
                };
            }
            self.screen.mode = *mode;
            if self.reconnect {
                self.screen.adapter[0] = 1;
            }
            if self.wrong_mode && mode.dmDisplayFrequency == 60 {
                self.screen.mode.dmPelsWidth = 1280;
            }
            DISP_CHANGE_SUCCESSFUL
        }
        fn require_plan(&self) -> Result<(), String> {
            Ok(())
        }
    }

    fn fake() -> FakeDisplay {
        FakeDisplay {
            screen: Screen {
                adapter: [0; 32],
                label: String::new(),
                monitor: "monitor".into(),
                mode: DEVMODEW {
                    dmPelsWidth: 1920,
                    dmPelsHeight: 1080,
                    dmBitsPerPel: 32,
                    dmDisplayFrequency: 144,
                    ..Default::default()
                },
            },
            fail_test: false,
            wrong_mode: false,
            reconnect: false,
            calls: Vec::new(),
        }
    }

    #[test]
    fn reconnect_after_write_does_not_confirm_or_restore_on_a_different_adapter() {
        let mut display = fake();
        display.reconnect = true;
        let before = display.screen.clone();
        assert!(apply_rate(&mut display, "monitor", &before, 60).is_err());
        assert_eq!(display.calls.len(), 2);
    }

    #[test]
    fn sixty_hertz_is_tested_written_and_verified_without_changing_geometry() {
        let mut display = fake();
        let before = display.screen.clone();
        assert!(apply_rate(&mut display, "monitor", &before, 60).is_ok());
        assert_eq!(display.calls, [(CDS_TEST, 60), (CDS_UPDATEREGISTRY, 60)]);
        assert_eq!(display.screen.mode.dmFields, DM_DISPLAYFREQUENCY);
        assert_eq!(display.screen.mode.dmPelsWidth, 1920);
    }

    #[test]
    fn unsupported_rate_and_failed_driver_test_do_not_write() {
        let mut display = fake();
        let before = display.screen.clone();
        assert!(apply_rate(&mut display, "monitor", &before, 120).is_err());
        assert!(display.calls.is_empty());
        display.fail_test = true;
        assert!(apply_rate(&mut display, "monitor", &before, 60).is_err());
        assert_eq!(display.calls, [(CDS_TEST, 60)]);
    }

    #[test]
    fn driver_change_to_wrong_resolution_restores_the_original_mode() {
        let mut display = fake();
        let before = display.screen.clone();
        display.wrong_mode = true;
        assert!(
            apply_rate(&mut display, "monitor", &before, 60)
                .unwrap_err()
                .contains("modo anterior foi reposto")
        );
        assert!(matches(&display.screen.mode, &before.mode));
        assert_eq!(display.calls.last(), Some(&(CDS_UPDATEREGISTRY, 144)));
    }

    #[test]
    fn windows_display_inventory_is_read_only() {
        assert_eq!(size_of::<DEVMODEW>(), 220);
        for screen in screens() {
            assert!(!screen.monitor.is_empty());
            assert!(screen.mode.dmPelsWidth > 0);
        }
    }
}
