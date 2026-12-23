# Winhance Power in Rust

The Windows x64 build includes this module for the installed power plan
inventory and the active plan GUID. It uses PowrProf directly and does not
change Windows settings. The WinUI app calls it through the two
`winhance_power_*` exports.

Install the Rust MSVC toolchain with the `x86_64-pc-windows-msvc` target and
the Visual Studio C++ build tools. MSBuild builds and copies the module.
The crate links the C runtime statically so both binaries require only
Windows libraries. Use `cargo fetch --locked` once if preparing an offline
build, then `cargo build --locked --offline`.

`winhance_resident.exe` owns the notification icon after sign-in or when
the WinUI window closes. It switches plans, restores the configured Windows
AC/DC settings, and applies the saved display rate in Rust. It performs at
most three display confirmations per cycle and stops once the rate matches.
It preserves the existing preferences format. The two processes transfer
ownership before opening the Winhance window or performing writes.

The resident embeds the desktop power setting allowlist. If the desktop
definitions change, rebuild Winhance.Core and regenerate the JSON using
`extras/Export-RustPowerPolicy.ps1`. The infrastructure parity test checks
the generated rules against the desktop definitions.

Run `cargo test --locked --offline --target x86_64-pc-windows-msvc` in this
directory to check discovery against Windows. The infrastructure test
`RustPowerPlanReaderTests` checks the same module through the .NET boundary.
Use `-p:WinhanceBuildRust=false` for a C# fallback build and exclude that
integration test when running a build without the module.
