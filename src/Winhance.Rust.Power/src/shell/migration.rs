//! Import a profile only after its Windows plan has been identified.
//! File-supplied program shortcuts and rules stay disabled until reviewed.
use super::*;
use crate::{automation, keys, ui};
use std::collections::{HashMap, HashSet};

const EXTRAS: &str = "WinhancePortableV1";
const SLOTS: &str = "TrayPowerPlanGuids";
const LABELS: &str = "PlanNames";

fn installed() -> Result<Vec<(Guid, String)>, String> {
    let mut plans = vec![];
    let result = winhance_power::visit_plans(|id, name, _| {
        plans.push((*id, String::from_utf16_lossy(name)));
        true
    });
    if result != 0 || plans.is_empty() {
        return Err("Não foi possível identificar os planos instalados.".into());
    }
    Ok(plans)
}

pub(super) fn label_profiles(doc: &mut Value) -> Result<(), String> {
    for (id, name) in installed()? {
        let id = id.to_string();
        if doc[CPU].get(&id).is_some() || doc[HZ].get(&id).is_some() || doc.get(EXTRAS).is_some() {
            doc[LABELS][id] = json!(name);
        }
    }
    Ok(())
}

pub(super) fn include_shortcuts(doc: &mut Value, data: &Value) -> Result<(), String> {
    let mut extra = json!({});
    if let Some(slots) = data.get(SLOTS).filter(|v| !v.is_null()) {
        extra[SLOTS] = slots.clone();
    }
    if data.get(keys::KEY).is_some() {
        extra[keys::KEY] = keys::Config::read(data).value();
    }
    if data.get(automation::KEY).is_some() {
        extra[automation::KEY] = json!(automation::Config::read(data)?);
    }
    if extra != json!({}) {
        doc[EXTRAS] = extra;
    }
    Ok(())
}

type Mapping = HashMap<Guid, Option<Guid>>;

fn label(doc: &Value, id: Guid) -> String {
    let guid = id.to_string();
    let name = doc[LABELS][&guid].as_str().unwrap_or("").trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        guid
    } else {
        format!(
            "{} ({})",
            name.chars().take(55).collect::<String>(),
            &guid[..8]
        )
    }
}

fn slots(extra: &Value) -> Result<Option<Vec<Option<Guid>>>, String> {
    let Some(list) = extra.get(SLOTS) else {
        return Ok(None);
    };
    let list = list
        .as_array()
        .filter(|v| v.len() <= 3)
        .ok_or("Atalhos inválidos.")?;
    let mut ids = HashSet::new();
    let mut result = vec![];
    for value in list {
        if value.is_null() || value.as_str() == Some("") {
            result.push(None);
        } else {
            let id: Guid = value.as_str().ok_or("Plano inválido.")?.parse()?;
            if !ids.insert(id) {
                return Err("Atalho repetido.".into());
            }
            result.push(Some(id));
        }
    }
    Ok(Some(result))
}

fn source_ids(doc: &Value, extras: bool) -> Result<Vec<Guid>, String> {
    let mut ids = Vec::new();
    for key in [CPU, HZ] {
        for id in doc[key]
            .as_object()
            .ok_or("Formato de perfil inválido.")?
            .keys()
        {
            ids.push(id.parse::<Guid>()?);
        }
    }
    if extras {
        let data = &doc[EXTRAS];
        if !data.is_object() {
            return Err("Cópia de atalhos inválida.".into());
        }
        ids.extend(slots(data)?.into_iter().flatten().flatten());
        let c = automation::Config::read(data)?;
        for id in [c.ac_plan, c.battery_plan, c.low_battery_plan]
            .into_iter()
            .flatten()
            .chain(c.apps.into_iter().map(|app| app.plan))
        {
            ids.push(id.parse()?);
        }
    }
    ids.sort_by_key(ToString::to_string);
    ids.dedup();
    Ok(ids)
}

// Reserve identical GUIDs first. A foreign backup must never silently overwrite
// a local plan that already has another profile in the same import.
fn match_plans(
    ids: &[Guid],
    local: &[(Guid, String)],
    mut choose: impl FnMut(Guid, &[(Guid, String)]) -> Option<Option<Guid>>,
) -> Result<Option<Mapping>, String> {
    let reserved: HashSet<_> = ids
        .iter()
        .copied()
        .filter(|id| local.iter().any(|(p, _)| p == id))
        .collect();
    let mut available: Vec<_> = local
        .iter()
        .filter(|(id, _)| !reserved.contains(id))
        .cloned()
        .collect();
    let mut map = Mapping::new();
    for &id in ids {
        let target = if reserved.contains(&id) {
            Some(id)
        } else if available.is_empty() {
            None
        } else {
            let Some(chosen) = choose(id, &available) else {
                return Ok(None);
            };
            if let Some(dest) = chosen {
                let index = available
                    .iter()
                    .position(|(p, _)| *p == dest)
                    .ok_or("Plano de destino repetido ou inválido.")?;
                available.remove(index);
            }
            chosen
        };
        map.insert(id, target);
    }
    Ok(Some(map))
}

fn remap(doc: &Value, map: &Mapping) -> Result<Value, String> {
    let mut result = json!({"WinhanceEnergy":1,CPU:{},HZ:{}});
    for key in [CPU, HZ] {
        for (src, entry) in doc[key].as_object().ok_or("Perfil inválido.")? {
            let Some(dest) = map.get(&src.parse::<Guid>()?).copied().flatten() else {
                continue;
            };
            let dest = dest.to_string();
            if result[key].get(&dest).is_some() {
                return Err("Plano de destino repetido.".into());
            }
            let mut value = entry.clone();
            if key == CPU {
                value["PlanGuid"] = json!(dest);
            }
            result[key][dest] = value;
        }
    }
    Ok(result)
}

fn restore_shortcuts(data: &mut Value, extra: &Value, map: &Mapping) -> Result<(), String> {
    let target = |s: &str| -> Option<String> {
        map.get(&s.parse::<Guid>().ok()?)
            .copied()
            .flatten()
            .map(|id| id.to_string())
    };
    if let Some(src) = slots(extra)? {
        let mapped: Vec<_> = src
            .iter()
            .map(|id| {
                id.and_then(|id| map.get(&id).copied().flatten())
                    .map(|id| id.to_string())
            })
            .collect();
        if mapped.iter().any(Option::is_some) {
            if let Some(last) = data["LastSelectedPowerPlanGuid"].as_str()
                && !mapped
                    .iter()
                    .flatten()
                    .any(|s| s.eq_ignore_ascii_case(last))
            {
                data["LastSelectedPowerPlanGuid"] = json!("");
            }
            data[SLOTS] = json!(mapped);
        }
    }
    if extra.get(automation::KEY).is_some() {
        let mut c = automation::Config::read(extra)?;
        c.enabled = false;
        for plan in [&mut c.ac_plan, &mut c.battery_plan, &mut c.low_battery_plan] {
            *plan = plan.as_deref().and_then(target);
        }
        if c.low_battery_plan.is_none() {
            c.low_battery_percent = None;
        }
        c.apps.retain_mut(|app| {
            if let Some(id) = target(&app.plan) {
                app.plan = id;
                true
            } else {
                false
            }
        });
        data[automation::KEY] = json!(c);
    }
    if let Some(raw) = extra.get(keys::KEY) {
        let mut config = keys::Config::read(extra);
        if *raw != config.value() {
            return Err("A cópia tem teclas ou ações desconhecidas.".into());
        }
        config.enabled = false;
        data[keys::KEY] = config.value();
    }
    Ok(())
}

pub(super) fn prepare(
    h: HWND,
    anchor: HWND,
    data: &mut Value,
    doc: &Value,
) -> Result<Option<bool>, String> {
    // Validate the source before rewriting any plan IDs.
    merge(&mut json!({}), doc)?;
    let extras = doc.get(EXTRAS).is_some()
        && confirm(
            h,
            "Incluir também os atalhos, as teclas e a automação disponíveis na cópia?\n\nAs teclas e a automação importadas ficam desligadas até as rever. Escolha Não para importar apenas os perfis de energia.",
        );
    let ids = source_ids(doc, extras)?;
    let local = installed()?;
    let Some(map) = match_plans(&ids, &local, |src, available| {
        let mut header = ui::choice(format!("Associar {} a…", label(doc, src)), false);
        header.enabled = false;
        let mut items = vec![header, ui::choice("Ignorar este plano", false)];
        items.extend(
            available
                .iter()
                .map(|(id, name)| ui::choice(format!("{name} ({})", &id.to_string()[..8]), false)),
        );
        match ui::menu(h, anchor, false, &items)? {
            1 => Some(None),
            n => available.get(n.checked_sub(2)?).map(|p| Some(p.0)),
        }
    })?
    else {
        return Ok(None);
    };
    let mut next = data.clone();
    merge(&mut next, &remap(doc, &map)?)?;
    if extras {
        restore_shortcuts(&mut next, &doc[EXTRAS], &map)?;
    }
    let mut message = String::from("Confirmar a importação dos perfis?\n");
    for id in ids.iter().take(12) {
        let name = map[id]
            .and_then(|dest| local.iter().find(|p| p.0 == dest))
            .map(|p| p.1.as_str())
            .unwrap_or("ignorado");
        message.push_str(&format!("\n{} → {name}", label(doc, *id)));
    }
    if ids.len() > 12 {
        message.push_str(&format!("\nMais {} planos.", ids.len() - 12));
    }
    if extras {
        message.push_str("\n\nInclui os atalhos escolhidos. Reveja os caminhos das aplicações antes de ligar as teclas ou a automação.");
    }
    message.push_str("\n\nO plano ativo do Windows não será alterado agora.");
    if !confirm(h, &message) {
        return Ok(None);
    }
    *data = next;
    Ok(Some(extras))
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
    const B: &str = "9aee83ba-3a57-4b4c-840a-e0267f1c4a86";
    const C: &str = "c51adc05-52c5-4ab1-ba65-74dde71bf717";
    fn profile() -> Value {
        json!({"WinhanceEnergy":1,CPU:{A:{"PlanGuid":A,"Version":1,"Values":[{
            "SettingId":"processor-min-state","Name":"CPU","Ac":true,
            "Subgroup":"54533251-82be-4824-96c1-47b60b740d00","Setting":"893dee8e-2bef-41e0-89c6-b55d0929964c","Value":0
        }]}},HZ:{A:[{"MonitorId":"panel","Hertz":60}],B:[{"MonitorId":"panel","Hertz":144}]}})
    }
    #[test]
    fn migrate_keeps_exact_ids_and_maps_foreign_profiles_and_rules() {
        let mut doc = profile();
        let data = json!({SLOTS:[B,A,null],keys::KEY:{"Enabled":true,"Keys":{"F4":"next-plan"}},
            automation::KEY:{"Enabled":true,"AcPlan":A,"BatteryPlan":B,"Apps":[{"Plan":A,"Path":"C:\\test.exe"}]},"Private":"secret"});
        include_shortcuts(&mut doc, &data).unwrap();
        assert!(!doc.to_string().contains("secret"));
        let ids = source_ids(&doc, true).unwrap();
        let a = A.parse().unwrap();
        let b = B.parse().unwrap();
        let c = C.parse().unwrap();
        let local = [(b, "B".into()), (c, "C".into())];
        let map = match_plans(&ids, &local, |src, choices| {
            assert_eq!(src, a);
            assert_eq!(choices.len(), 1);
            Some(Some(c))
        })
        .unwrap()
        .unwrap();
        let mut dst = json!({"Theme":"dark","LastSelectedPowerPlanGuid":B,"Other":123});
        merge(&mut dst, &remap(&doc, &map).unwrap()).unwrap();
        restore_shortcuts(&mut dst, &doc[EXTRAS], &map).unwrap();
        assert_eq!(dst[CPU][C]["Values"][0]["Value"], 0);
        assert_eq!(dst[CPU][C]["PlanGuid"], C);
        assert!(dst[CPU].get(A).is_none());
        assert_eq!(dst[HZ][C][0]["Hertz"], 60);
        assert_eq!(dst[HZ][B][0]["Hertz"], 144);
        assert_eq!(dst[SLOTS], json!([B, C, null]));
        assert_eq!(dst["LastSelectedPowerPlanGuid"], B);
        assert_eq!(dst[keys::KEY]["Enabled"], false);
        assert_eq!(dst[keys::KEY]["Keys"]["F4"], "next-plan");
        assert_eq!(dst[automation::KEY]["Apps"][0]["Plan"], C);
        assert_eq!(dst[automation::KEY]["Enabled"], false);
        assert_eq!(dst["Theme"], "dark");
        assert_eq!(dst["Other"], 123);
    }
    #[test]
    fn mapping_rejects_collisions_and_handles_cancel_and_skip() {
        let a = A.parse().unwrap();
        let b = B.parse().unwrap();
        let c = C.parse().unwrap();
        let local = [(b, "B".into()), (c, "C".into())];
        assert!(match_plans(&[a, b], &local, |_, _| Some(Some(b))).is_err());
        assert!(match_plans(&[a, b], &local, |_, _| None).unwrap().is_none());
        let map = match_plans(&[a, b], &local, |_, _| Some(None))
            .unwrap()
            .unwrap();
        let doc = remap(&profile(), &map).unwrap();
        assert_eq!(doc[CPU], json!({}));
        assert!(doc[HZ].get(A).is_none());
        assert_eq!(doc[HZ][B][0]["Hertz"], 144);
        assert!(slots(&json!({SLOTS:[A,A]})).is_err());
    }
    #[test]
    fn portable_file_restores_profiles_and_preserves_local_preferences() {
        let dir = std::env::temp_dir().join(format!(
            "Winhance-portable-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("portable.json");
        let target = dir.join("local.json");
        let original = br#"{"Theme":"dark","Other":123}"#;
        std::fs::write(&target, original).unwrap();
        let mut src = if let Some(copy) = std::env::var_os("WINHANCE_TEST_COPY") {
            preferences::Preferences::read(Path::new(&copy))
                .unwrap()
                .data
        } else {
            profile()
        };
        src[HZ] = Value::Null;
        src[keys::KEY] = json!({"Enabled":true, "Keys":{"F4":"next-plan"}});
        let mut doc = backup(&src);
        include_shortcuts(&mut doc, &src).unwrap();
        label_profiles(&mut doc).unwrap();
        winhance_power::storage::write_json_atomic(
            &file,
            None,
            &serde_json::to_vec_pretty(&doc).unwrap(),
            || true,
        )
        .unwrap();
        let reread: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(doc, reread);
        merge(&mut json!({}), &reread).unwrap();
        let ids = source_ids(&reread, true).unwrap();
        let local: Vec<_> = ids.iter().map(|id| (*id, id.to_string())).collect();
        let map = match_plans(&ids, &local, |_, _| panic!()).unwrap().unwrap();
        let mut edit = editor::Edit::open(&target).unwrap();
        merge(&mut edit.prefs.data, &remap(&reread, &map).unwrap()).unwrap();
        restore_shortcuts(&mut edit.prefs.data, &reread[EXTRAS], &map).unwrap();
        edit.persist(&target, || true).unwrap();
        let result = preferences::Preferences::read(&target).unwrap().data;
        assert_eq!(result[CPU], src[CPU]);
        assert_eq!(result[keys::KEY]["Enabled"], false);
        assert_eq!(result["Other"], 123);
        assert_eq!(
            std::fs::read(target.with_extension("json.bak")).unwrap(),
            original
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn same_pc_old_format_roundtrips_with_no_prompt_for_plan_mapping() {
        let doc = profile();
        let local = [
            (A.parse().unwrap(), "A".into()),
            (B.parse().unwrap(), "B".into()),
        ];
        let map = match_plans(&source_ids(&doc, false).unwrap(), &local, |_, _| panic!())
            .unwrap()
            .unwrap();
        assert_eq!(remap(&doc, &map).unwrap(), doc);
    }
}
