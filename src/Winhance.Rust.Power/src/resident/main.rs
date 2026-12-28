#![windows_subsystem = "windows"]

mod automation;
mod display;
mod history;
#[allow(dead_code)]
mod keys;
mod power;
mod preferences;
mod runtime;
mod watch;
use runtime::{WorkStatus, tray};
fn main() {
    if let Err(error) = runtime::run(false) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
