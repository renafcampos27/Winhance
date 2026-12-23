use crate::editor::Edit;
use serde_json::json;
pub fn rates(id: &str) -> Result<(u32, Vec<u32>), String> {
    let connected = screens();
    let screen = unique_screen(&connected, id).ok_or("Ecrã indisponível")?;
    let mut list: Vec<_> = available_rates(screen).collect();
    list.sort_unstable();
    list.dedup();
    if list.is_empty() {
        return Err("Sem frequências compatíveis".into());
    }
    Ok((screen.mode.dmDisplayFrequency, list))
}
pub fn change(path: &Path, plan: Guid, id: &str, hz: u32) -> Result<(), String> {
    set_plan_rate(path, plan, plan, id, hz)
}
pub fn set_plan_rate(
    path: &Path,
    active: Guid,
    plan: Guid,
    id: &str,
    hz: u32,
) -> Result<(), String> {
    check_active(active)?;
    if !crate::power::installed(plan)? {
        return Err("Plano indisponível".into());
    }
    let connected = screens();
    let screen = unique_screen(&connected, id).ok_or("Ecrã indisponível")?;
    if !available_rates(screen).any(|n| n == hz) {
        return Err("Frequência indisponível".into());
    }
    let mut edit = Edit::open(path)?;
    let profile = edit.profile("DisplayRefreshProfilesV1", plan, json!([]))?;
    let items = profile.as_array_mut().ok_or("Perfil de ecrã inválido")?;
    items.retain(|v| {
        !v["MonitorId"].as_str().is_some_and(|old| {
            old.eq_ignore_ascii_case(id)
                || (unique_screen(&connected, old).is_none()
                    && winhance_power::panel::replacement(old)
                        .is_some_and(|new| new.eq_ignore_ascii_case(id)))
        })
    });
    items.push(json!({"MonitorId":id,"Hertz":hz}));
    resolve_entries(
        Vec::<Refresh>::deserialize(&*profile).map_err(|e| e.to_string())?,
        &connected,
        winhance_power::panel::replacement,
    )?;
    if plan != active {
        return edit.save(path, active);
    }
    let mut io = WindowsDisplay { plan };
    apply_rate(&mut io, id, screen, hz)?;
    if let Err(err) = edit.save(path, plan) {
        let undo = io
            .current(id)
            .filter(|now| {
                now.adapter == screen.adapter
                    && same_format(&now.mode, &screen.mode)
                    && now.mode.dmDisplayFrequency == hz
            })
            .ok_or("O ecrã mudou.".to_string())
            .and_then(|now| apply_rate(&mut io, id, &now, screen.mode.dmDisplayFrequency));
        return Err(match undo {
            Ok(()) => format!("{err} Frequência anterior reposta."),
            Err(e) => format!("{err} Falha ao repor frequência: {e}"),
        });
    }
    Ok(())
}

pub fn validate_import(data: &serde_json::Value) -> Result<(), String> {
    let entries = Vec::<Refresh>::deserialize(data).map_err(|e| e.to_string())?;
    resolve_entries(entries, &[], |_| None).map(|_| ())
}
