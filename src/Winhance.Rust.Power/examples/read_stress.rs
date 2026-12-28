//! Reads the plans many times at once and counts incomplete answers. Writes nothing.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use winhance_power::*;
fn main() {
    let (none, few, no_active, runs) = (
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
    );
    let errors = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let threads: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(8);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(12);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while std::time::Instant::now() < end {
                    runs.fetch_add(1, Relaxed);
                    if let Err(error) = active_scheme() {
                        none.fetch_add(1, Relaxed);
                        *errors
                            .lock()
                            .unwrap()
                            .entry(format!("{error:?}"))
                            .or_insert(0) += 1;
                    }
                    let (mut count, mut active) = (0, 0);
                    visit_plans(|_, _, on| {
                        count += 1;
                        active += u32::from(on);
                        true
                    });
                    if count < 3 {
                        few.fetch_add(1, Relaxed);
                    }
                    if active != 1 {
                        no_active.fetch_add(1, Relaxed);
                    }
                }
            });
        }
    });
    println!(
        "threads {threads} runs {runs:?} no active scheme {none:?} missing plans {few:?} active not marked {no_active:?} errors {:?}",
        errors.lock().unwrap()
    );
}
