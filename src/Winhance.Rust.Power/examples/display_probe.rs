//! Asks Windows to test each listed rate. CDS_TEST never changes the screen.
use windows_sys::Win32::Graphics::Gdi::*;
use winhance_power::display::*;
fn main() {
    for screen in screens() {
        let now = screen.mode;
        println!(
            "{} {}x{} {} Hz, size {} of {}, extra {}, fields {:#x}",
            screen.label,
            now.dmPelsWidth,
            now.dmPelsHeight,
            now.dmDisplayFrequency,
            now.dmSize,
            size_of::<DEVMODEW>(),
            now.dmDriverExtra,
            now.dmFields
        );
        for hertz in [60, 144] {
            let mut mode = now;
            mode.dmFields = DM_DISPLAYFREQUENCY;
            mode.dmDisplayFrequency = hertz;
            let ours = change(&screen.adapter, &mode, CDS_TEST);
            println!("  {hertz} Hz: test {ours}");
        }
    }
}
