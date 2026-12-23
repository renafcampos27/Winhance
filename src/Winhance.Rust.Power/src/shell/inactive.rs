// Editing a dormant scheme must never call PowerSetActiveScheme.
fn dormant(
    io: &mut impl PowerIo,
    active: Guid,
    target: Guid,
    entries: &[Entry],
    save: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    if target == active {
        return Err("O plano já está ativo".into());
    }
    require_active(io, active)?;
    let mut changes = Vec::new();
    for e in entries {
        let old = read_back(io, target, e)?;
        if old != e.value {
            changes.push((e, old))
        }
    }
    let mut attempted = 0;
    let result = (|| {
        for &(e, _) in &changes {
            require_active(io, active)?;
            attempted += 1;
            io.write(target, e.key, e.value)
                .map_err(|c| format!("{} · Windows {c}", e.name))?;
        }
        for e in entries {
            let actual = read_back(io, target, e)?;
            if actual != e.value {
                return Err(mismatch(e, e.value, actual, true));
            }
        }
        require_active(io, active)?;
        save()
    })();
    if let Err(e) = result {
        let mut failed = false;
        for &(entry, old) in changes[..attempted].iter().rev() {
            if io.write(target, entry.key, old).is_err() || io.read(target, entry.key) != Ok(old) {
                failed = true
            }
        }
        return if failed {
            Err(format!("{e} Falha ao repor o plano."))
        } else {
            Err(e)
        };
    }
    Ok(!changes.is_empty())
}
pub fn repair(path: &Path, active: Guid, target: Guid) -> Result<bool, String> {
    let _guard = lock_edits()?;
    let prefs = Preferences::read(path).map_err(|e| e.to_string())?;
    let entries = cpu_entries(&prefs, target, has_battery())?;
    if entries.is_empty() || !installed(target)? {
        return Err("Sem valores de CPU guardados para este plano.".into());
    }
    if active == target {
        let changed = reconcile(&mut WindowsPower, target, &entries, false)?;
        crate::plans::schedule_check();
        Ok(changed)
    } else {
        dormant(&mut WindowsPower, active, target, &entries, || Ok(()))
    }
}
pub fn change_other(
    path: &Path,
    active: Guid,
    target: Guid,
    s: &Setting,
    ac: Option<bool>,
    value: u32,
) -> Result<(), String> {
    let _guard = lock_edits()?;
    if !installed(target)? {
        return Err("Plano indisponível".into());
    }
    let mut edit = Edit::open(path)?;
    let entries = prepare(&mut edit, target, s, ac, value)?;
    dormant(&mut WindowsPower, active, target, &entries, || {
        edit.save(path, active)
    })
    .map(|_| ())
}
#[cfg(test)]
mod integrity_tests {
    use super::*;
    pub(super) struct Sim {
        pub(super) plan: Guid,
        pub(super) values: std::collections::HashMap<(Guid, Key), u32>,
        pub(super) activations: usize,
        pub(super) writes: usize,
    }
    impl PowerIo for Sim {
        fn read(&self, p: Guid, k: Key) -> Result<u32, u32> {
            self.values.get(&(p, k)).copied().ok_or(2)
        }
        fn write(&mut self, p: Guid, k: Key, v: u32) -> Result<(), u32> {
            self.writes += 1;
            self.values.insert((p, k), v);
            Ok(())
        }
        fn activate(&mut self, p: Guid) -> Result<(), u32> {
            self.activations += 1;
            self.plan = p;
            Ok(())
        }
        fn active(&self) -> Result<Guid, u32> {
            Ok(self.plan)
        }
    }
    pub(super) fn example() -> (Sim, Guid, Vec<Entry>) {
        let a: Guid = "381b4222-f694-41f0-9685-ff5bb260df2e".parse().unwrap();
        let b: Guid = "c51adc05-52c5-4ab1-ba65-74dde71bf717".parse().unwrap();
        let mut io = Sim {
            plan: a,
            values: Default::default(),
            activations: 0,
            writes: 0,
        };
        let mut entries = vec![];
        for (id, old) in [
            ("processor-min-state", 5),
            ("processor-core-parking-min-cores", 100),
        ] {
            let r = field(id).unwrap();
            for ac in [true, false] {
                let key = Key {
                    setting: r.setting.parse().unwrap(),
                    subgroup: r.subgroup.parse().unwrap(),
                    ac,
                };
                io.values.insert((b, key), old);
                entries.push(Entry {
                    key,
                    name: id.into(),
                    value: 0,
                    retry_cpu_zero: true,
                });
            }
        }
        (io, b, entries)
    }
    #[test]
    fn inactive_zero_repair_preserves_active_plan() {
        let (mut io, b, e) = example();
        let a = io.plan;
        assert_eq!(dormant(&mut io, a, b, &e, || Ok(())), Ok(true));
        assert_eq!(io.plan, a);
        assert_eq!(io.activations, 0);
        assert_eq!(io.writes, 4);
        assert!(io.values.values().all(|v| *v == 0));
        assert_eq!(dormant(&mut io, a, b, &e, || Ok(())), Ok(false));
        assert_eq!(io.writes, 4);
    }
    #[test]
    fn dormant_storage_failure_rolls_back() {
        let (mut io, b, e) = example();
        let a = io.plan;
        let before = io.values.clone();
        assert!(dormant(&mut io, a, b, &e, || Err("storage".into())).is_err());
        assert!(io.values == before);
        assert_eq!(io.activations, 0);
    }
    #[test]
    fn late_reset_is_repaired_once_and_second_reset_only_reported() {
        let (mut io, b, e) = example();
        assert!(reconcile(&mut io, b, &e, false).is_err());
        assert_eq!(io.writes, 0);
        io.plan = b;
        assert_eq!(reconcile(&mut io, b, &e, false), Ok(true));
        assert_eq!(reconcile(&mut io, b, &e, true), Ok(false));
        io.values.insert((b, e[0].key), 5);
        assert!(reconcile(&mut io, b, &e, true).is_err());
        assert_eq!(io.writes, 4);
    }
}

pub fn fill_missing(edit: &mut Edit, plan: Guid) -> Result<(), String> {
    let existing = saved(&edit.prefs, plan)?;
    for s in fields(plan) {
        for (ac, n) in [(true, s.ac), (false, s.dc)] {
            if let Some(value) = n
                && !existing.contains_key(&(s.id.to_string(), ac))
            {
                prepare(edit, plan, &s, Some(ac), value)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn profile_copy_matches_and_repairs_without_activation() {
    use super::power::integrity_tests::*;
    let Some(copy) = std::env::var_os("WINHANCE_TEST_COPY") else {
        return;
    };
    let prefs = Preferences::read(Path::new(&copy)).unwrap();
    let (mut io, b, _) = example();
    let a = io.plan;
    let mut entries = cpu_entries(&prefs, b, true).unwrap();
    entries.retain(|e| io.values.contains_key(&(b, e.key)));
    if entries.len() != 4 {
        return;
    }
    assert!(dormant(&mut io, a, b, &entries, || Ok(())).is_ok());
    assert_eq!(io.activations, 0);
    for e in &entries {
        assert_eq!(io.read(b, e.key), Ok(e.value))
    }
    println!(
        "AC/DC saved profile verified with {} simulated writes",
        io.writes
    );
}
