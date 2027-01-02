# Winhance improvement plan

Recorded on 13 December 2026 for [renafcampos27/Winhance](https://github.com/renafcampos27/Winhance). The numbers follow the original review. Phase 1 starts with display recognition. Points 2, 3, 4, 5, 7 and 8 follow in stages. Point 6, automatic switching based on charger, battery level or games, is outside this plan.

## 1. Recognise displays and recover saved refresh rates

The 12 December review found two paths for the CMN1521 panel. Balanced referenced both paths at 144 Hz. High performance referenced the older path at 144 Hz and Power saver referenced it at 60 Hz. Windows reported one connected display. These numbers describe the observed profiles. Every PC must use its own saved values and supported modes.

- Use the exact monitor identity first. Recover changed paths using reliable hardware evidence and consolidate equivalent entries. Keep ambiguous displays and conflicting values separate.
- Use the same rules in the Energy editor, when saving, at sign-in and in the Rust tray process. Preserve per-plan choices, unrelated preferences, disconnected external monitors and legacy backups.
- Verify the active plan and requested rate. Stop automatic readings after success. Bound retries during startup and handle reconnection through events. Respect the user's preference against continuous polling.
- Test changed paths, multiple and identical displays, incompatible modes, conflicts, failed writes, plan changes and repeated loads. Check a copy of the real profiles. Record hardware checks separately.

## 2. Fix layout errors and improve responsiveness

One session on 12 December recorded a WinUI layout cycle shortly after display settings were edited. The triggering control still needs to be identified.

- Reproduce resizing, scrolling, saving, changing plans and navigating away. Record first usable frame, time to open Energy, edit latency and query counts before and after each change.
- Defer unrelated work, reuse recent plan data, update only affected rows and avoid redundant layout work. Coalesce successive numeric edits while flushing the final value on focus loss, plan change and close.
- Cache unsupported Windows features appropriately and handle missing scheduled tasks without repeated warnings. Verify refresh after genuine changes.

## 3. Continue the Rust migration

The previous roadmap used Rust stages 6–11. Keep those internal stages distinct from this plan's numbering. On 12 December the resident used about 3 MB private memory and 17.2 MB working set, with 0.36 s of CPU time over roughly 163 minutes. Measure each new build under equivalent conditions.

1. Complete the power and display operations shared by WinUI and the tray.
2. Move Windows settings reads and writes in measured batches.
3. Migrate configuration, backups and restoration with round-trip tests on older files.
4. Evaluate native service and scheduled task queries.
5. Evaluate application inventory and management.
6. Compare native interface options against WinUI for usability, accessibility, speed and resource use before committing to a rewrite.

Require parity tests and a measured benefit for each performance change. Keep the existing single-window workflow, translated labels and preference compatibility.

## 4. Verify power profiles

- Show saved and Windows values for AC and battery separately, including CPU minimum and maximum, boost, EPP and display frequency. Distinguish confirmed, pending and rejected settings.
- Verify after edits, sign-in and plan selection. Retry transient failures within limits. Stop after confirmation and report the exact setting if Windows rejects it.
- Test 0%, 5% and 10% minimum CPU values, rapid edits, a plan switch during a write, unsupported options, rollback and reopening the app. Preserve the final user choice.

## 5. Improve the tray menu

- Show the three user-selected installed plans, active plan, saved Hz and last confirmation state. Provide direct access to Energy, the main window and Exit.
- Use green for Power saver, blue for Balanced and orange for High performance, with text and an active marker for accessibility. Handle custom plans without guessing from their names.
- Use the last confirmed state for the tooltip, notify on failures and avoid periodic reads. Check keyboard navigation, Explorer restart and transfer between the resident and the main window.

## 7. Improve updates and installation

- Keep the independent Winhance (renafcampos27) installer identity and the fork's [Releases](https://github.com/renafcampos27/Winhance/releases) as the download source. Preserve the existing choice to disable background update checks.
- Use one version source, generate SHA-256 checksums, preserve preferences, back up before upgrades and recover from interrupted installation. Replace broad directory deletion with removal of files owned by the installer.
- Validate fresh installs, upgrades, uninstallation and WinGet identification on isolated machines. Treat publishing releases and submitting a distinct WinGet package as separate external actions requiring approval.

## 8. Additional improvements

- First, add configuration backup before updates, individual setting recovery, export of all power profiles, unsupported CPU setting detection and a simpler Energy page.
- Then evaluate compact layout, log rotation, unused dependencies and resources, faster search and optional keyboard shortcuts.
- Verify export and import on a second hardware configuration. Preserve existing settings when a target device or capability is missing.

## Delivery record

### Phase 1 · 13 December 2026

The WinUI editor and Rust resident now use the same Rust function to check a changed panel path against Windows. Exact matches take priority. Recovery requires one active display of that model, a built-in connection, the same parent and output UID, and a change limited to the numeric instance segment. The new path must also be present in the independently controllable display list. An unavailable native library falls back to exact matches.

The app resolves profiles in memory during browsing, startup and plan changes. The next explicit Hz save consolidates equivalent paths in the normal atomic preferences write. Conflicts without an exact match require a choice. On reconnection, a monitor arrival notification triggers a bounded check. Successful confirmation ends the cycle. A successful save updates the editor from the verified result.

| Copied profile | Saved entries | Exact matches before recovery | Effective entries after recovery | Rate supported at 1920 × 1080 |
|---|---:|---:|---:|---:|
| Equilibrado | 2 | 1 | 1 | 144 Hz |
| Elevado desempenho | 1 | 0 | 1 | 144 Hz |
| Poupança de energia | 1 | 0 | 1 | 60 Hz |

The profile replay used a temporary copy and read-only Windows display discovery. Driver writes, plan transitions and rejection paths were exercised with test doubles. Physical validation still requires sign-in, switching the three plans through the tray and the window, and unplugging and reconnecting a monitor. A second identical monitor should keep its own settings.

The x64 Release build succeeded. Test runs passed 19 Rust tests, 32 display-service tests and 11 WinUI monitor tests. The local installer is `Downloads\Instalar_Winhance_Renafcampos27_Fase1.exe` under the user's Windows profile. Both packaged Rust inputs matched the release binaries. The settings file hash matched before and after the checks. Installation and live hardware switching remain pending.

Installer SHA-256 is `FCC6DBF794A1CF53BAA453BA5C975B69C41E1F4CFDE4D3497F9263714EE1C823`. Phase 2 starts with reproducing the WinUI layout cycle.

References for the Windows APIs used in this phase include [active display paths](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-querydisplayconfig), [target device identity](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-displayconfig_target_device_name) and [monitor interface notifications](https://learn.microsoft.com/en-us/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_register_notification).

### Phase 1 follow-up · Repeated refresh warnings · 13 December 2026

The installed 4–5 December build reported the former CMN1521 path as disconnected three times on launch. Equilibrado already matched the live 144 Hz mode. Restarting started another verification cycle. The release build resolves one screen per plan with the saved choices of 144, 144 and 60 Hz respectively.

The window and Rust tray stop checking after the connected targets match. When no saved target is available, they allow up to three checks for startup and then wait quietly for a new event. Failed driver requests still produce an error after the retry limit. No display preferences are removed.

| Simulated profile | Checks before → after | Warnings before → after |
|---|---|---|
| One confirmed, one absent | 3 → 1 | 1 → 0 |
| All targets absent | 3 → 3 | 1 → 0 |

Validation passed 20 Rust, 32 display-service and 14 UI monitor tests. Evidence is in `artifacts/display-notifications/`. The preferences file hash remained unchanged. The new installer supersedes the earlier Phase 1 package. Installation, a physical reboot and actual monitor reconnection remain untested.

Installer `Downloads\Instalar_Winhance_Renafcampos27_Fase1_Hz.exe` has SHA-256 `15A995FD1518639F67046B40D62ABF15E516A705287CCAB066778A2AE8CFC1D6`.

### Phase 2 · Energy responsiveness · 15 December 2026

The x64 Release build uses a bounded, virtualized WinUI list for Energy. Other settings pages keep their existing scroll host. Recycled cards detach old handlers. Plan options share a single queued selection update. A successful Hz edit normally updates the existing row. The original monitor selection is retained for inactive plans. Explicit refresh still reads the inventory again.

Numeric edits use a 180 ms quiet period. Focus loss, navigation away, plan selection and shutdown request an immediate flush. The queue serializes writes and preserves edits made during an earlier save. Manual saving keeps the progress terminal. Automatic saving uses the inline result. Hardware diagnostics now run after the first interactive view starts rendering. A timestamp is written to the startup log.

Opening Energy immediately after loading checks the active plan before reusing up to two seconds of data. Power inventory readers share a snapshot, with explicit invalidation and active-plan checks. Reading only a plan no longer enumerates every power value. Missing optional tasks are cached for 30 seconds. Access failures remain visible and are retried on the next request.

#### Validation

Three alternating runs per build used the installed Phase 1 Hz assemblies and the Phase 2 Release assemblies in an isolated off-screen WinUI window on this PC. The test read Windows settings and replaced preferences, profile writes, plan activation and display changes with test doubles. Each run opened Energy after discovery, resized the window 12 times, scrolled, browsed plans, saved a simulated refresh rate, edited the real CPU minimum NumberBox eight times ending at 0%, drained the queue and reopened Energy.

| Metric | Phase 1 Hz | Phase 2 |
|---|---:|---:|
| Energy navigation to first rendering event, median | 3,375 ms | 1,316 ms |
| Energy navigation to second rendering event, median | 3,491 ms | 1,421 ms |
| Numeric inputs created by that point | 24 | 2 |
| Full power reads across load, entry and re-entry | 3 | 2 |
| Profile writes per burst | 8 | 1 |
| Eight edits including simulated input delays and final flush, median | 458 ms | 420 ms |
| Additional writes from scrolling | 0 | 0 |

These are page timings. End-to-end launch, actual driver latency and physical keyboard focus still need interactive validation. The 12 December layout cycle did not recur in the baseline or the updated runs, so its original cause remains open. A separate simulated plan switch received the final 10% write before activation. Sound still displayed its seven rows. The live preferences file hash was unchanged. During the final read-only check, Windows reported 60 Hz with Equilibrado active and 144 Hz saved. No Winhance process was detected. The cause of the mismatch was not established. No continuous monitor checks were introduced.

All 332 selected UI tests and 193 infrastructure tests passed. Logs and probe sources are under `artifacts/phase2/` including `old2.log` through `old4.log`, `new2.log` through `new4.log` and `switch.log`. Existing NuGet warnings for System.Security.Cryptography.Xml and System.Security.Cryptography.Pkcs 10.0.7 remain. The installer uses the same fork identity and includes the Phase 1 fixes. It was built locally and has not been installed or published.

Installer `Downloads\Instalar_Winhance_Renafcampos27_Fase2.exe` has SHA-256 `58BCC1C32ED6D1DD6DD417631E9700A46B4D3A5A127AF36881B9B9253A504B68`.

Microsoft references for this work include [WinUI list virtualization](https://learn.microsoft.com/en-us/windows/apps/develop/performance/optimize-gridview-and-listview) and [diagnosing layout cycles](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.debugsettings.layoutcycletracinglevel?view=windows-app-sdk-1.8).

### Phase 3 · Rust stage 6 · Power and display reads · 15 December 2026

The window and tray share native code for AC and battery values and display discovery. Discovery and validation request only the settings they need. Each source distinguishes zero from a missing result. The window falls back to the full Windows query if the active plan changes during the batch, the keys are invalid, no values match or the native reader is unavailable. The managed display reader remains available for compatibility. No polling was added. Existing write, rollback and preference formats are unchanged.

On this PC the full Windows inventory contained 173 settings. Both readers agreed on the 38 available and three missing entries out of 41 requested by Energy. Monitor identity, current mode and compatible rates matched the managed reader using [EnumDisplaySettingsW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaysettingsw).

| x64 Release sample | Full AC/DC query median | Requested AC/DC query median |
|---|---:|---:|
| 1 | 767.222 ms | 50.053 ms |
| 2 | 862.998 ms | 57.777 ms |
| 3 | 530.346 ms | 35.728 ms |

Each sample alternated the readers over 11 measurements per reader after warmup. Build activity overlapped the runs. Reading fewer settings accounts for part of the improvement. These timings apply only to this query. Display scans varied in both directions. A full scan allocated 66,448 bytes on the managed thread before and 2,848 after. This excludes native allocations. App startup, resident memory and sustained CPU use still need comparable runs.

Selected tests passed in Rust (21), infrastructure (206) and UI (332). The x64 Release parity tests used the same infrastructure and native library hashes as the installer inputs. See `artifacts/phase3/` for the logs, including `sample1.log` through `sample3.log` and `inputs.json`. The user preferences hash remained unchanged. No live driver writes, sign-in or installation were tested. Existing NuGet warnings for System.Security.Cryptography.Xml and System.Security.Cryptography.Pkcs 10.0.7 remain.

Continue stage 6 by comparing the remaining write and verification paths with simulated failures before moving Windows settings in batches. The later configuration, service, inventory and interface stages remain open.

During installer compression all three Release checks passed again. The AC/DC medians rose to 20,735 ms and 1,526 ms respectively under this load (`release-final.log`). Avoid using these measurements to predict normal page latency.

Installer `Downloads\Instalar_Winhance_Renafcampos27_Fase3.exe` has SHA-256 `362E39229883D09B0B530B04DF0CA611C18B4F11093A49B2F46F9013685F1DF1`.

### Phase 3 · Rust stages 6 and 7 · 18 December 2026

Stage 6 now shares Windows power index reads, writes, plan activation and display mode changes between the tray and window. The window retains managed compatibility paths if the DLL or export cannot load. Windows errors are returned directly. Profile validation, retry, error reporting and transaction sequencing remain in the calling layer. No background polling was added. The tray checks the adapter on confirmation and restoration after a display write.

Three simulated PowerCfgApplier failures reproduced before the fix and passed afterwards. The app now verifies after activation, includes an attempted battery write in rollback even if the provider returned an error, and checks for a plan switch before reporting success. Recovery checks the restored values and avoids reactivating a different plan. A separate fake display test covers reconnection on a different adapter.

Stage 7 migrates the numeric registry batch. Discovery opens each exact key path once and passes its resolved handle to Rust. The native reader distinguishes absent values, zero, signed DWORD and QWORD values. Native int and long writes verify type and bits. Other types, single-value queries, key management and permission handling stay managed. The next batch can evaluate strings and binary data separately. Tests used a unique volatile HKCU key and removed it afterwards.

The final Release comparison used 32 DWORD values in one synthetic key, 11 alternating samples of 20 calls each. Median time was 1.2774 ms for reopening the key per value and 0.3077 ms with grouping and Rust. The baseline emulates the earlier lookup loop. This measures a grouped workload, including fewer key opens. It does not measure overall startup, RAM, CPU or a pure language effect.

Release checks in `artifacts/stages67/` include 23 Rust tests and 253 selected infrastructure tests passing. The full UI run passed 5,109 of 5,115. The same six failures reproduced with the previous Phase 3 core, infrastructure and native libraries in an isolated copy using the current UI tests. They cover one catalog snapshot, the Explorer IconUnderline default and four icon-loading COM errors. Existing NuGet warnings remain. See before.log, rust.log, infra.log, ui-final.log, previous-ui.log and inputs.json.

No live power or display writes were requested by the tests. At 01:02:29 Windows recorded the already installed resident switching from Elevado desempenho to Equilibrado. The backup matched the initial hash and only LastSelectedPowerPlanGuid changed. That selection was preserved. Physical switching, sign-in, driver rejection and the upgrade remain unverified.

Local installer Downloads\Instalar_Winhance_Renafcampos27_Rust_6_7.exe was built without installation or publication. SHA-256 is 2FBCBE6CFE860F0EDE4011CF693CB4927760089D31579594CDB5B24A5506F47A.

Windows API references include [PowerWriteACValueIndex](https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powerwriteacvalueindex), [ChangeDisplaySettingsExW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changedisplaysettingsexw) and [RegQueryValueExW](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regqueryvalueexw).

### Phase 3 · Rust stages 8 and 9 · 18 December 2026

Stage 8 extends existing atomic storage. Rust checks UTF-8 and BOM-marked UTF-16/32, rejects corrupt configuration data and checks the temporary bytes before replacing an export. The managed fallback also stages configuration writes. Generated backup names include a unique suffix. File imports and backup restores now share the same section and version checks before legacy migration. Serialization and parsing run off the UI thread. Typed configuration migration, review and application remain in C#. The Windows system restore mechanism is unchanged.

Tests used temporary copies of the pre-migration sample (89,775 bytes) and the 28 February 2026 backup (66,313 bytes). Each decoded document matched its source. After migration, serializing, reloading and serializing again produced the same configuration. Cancellation preserved the original file. The source backup and live preferences matched their initial hashes. No older configuration was applied to Windows.

Stage 9 uses one Rust Task Scheduler connection per discovery batch. Individual lookups, writes, injected providers and error handling keep their existing paths. Only confirmed missing folders and tasks enter the 30-second absence cache. For named services, Rust requests status only. The existing managed fallback, wildcard enumeration and service controls remain available. No background polling was added.

| Read-only comparison | Earlier median | New median |
|---|---:|---:|
| 19 task paths, run 1 | 72.116 ms | 15.658 ms |
| 19 task paths, run 2 | 69.749 ms | 15.700 ms |
| 19 task paths, run 3 | 72.232 ms | 16.499 ms |
| Three service statuses, run 1 | 0.875 ms | 0.431 ms |
| Three service statuses, run 2 | 0.860 ms | 0.423 ms |
| Three service statuses, run 3 | 0.848 ms | 0.413 ms |

Each Release run used nine alternating measurements per implementation. The task set included 18 catalog paths and one deliberately missing path. Thirteen returned a status. Results agreed with managed queries. The service comparison used EventLog, Schedule and RpcSs. These measurements include connection reuse and exclude actual restarts, startup and total memory use.

All 24 Rust and 302 selected infrastructure tests passed. The full UI suite passed 5,114 of 5,120 including all 101 focused configuration tests. The six failures matched stages 6 and 7 by test name. Build warnings include the existing cryptography package advisories. Logs, repeated samples and input hashes are under artifacts/stages89/. The installer inputs matched the tested binaries. Installation, the interactive picker and live restoration remain untested.

Local installer Downloads\Instalar_Winhance_Renafcampos27_Rust_8_9.exe has SHA-256 E2BAFBADD49FD0B26813767354EB1FF0A5435CCA853EAA67C48736FEB1A5DD66. No publication or installation was performed.

Microsoft references include [Task Scheduler connections](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/nf-taskschd-itaskservice-connect), [service status](https://learn.microsoft.com/en-us/windows/win32/api/winsvc/nf-winsvc-queryservicestatus) and [file replacement](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew).
 
### Phase 3 · Rust stages 10 and 11 · 18 December 2026

Stage 10 reads the desktop uninstall inventory in Rust, reusing already resolved registry roots including interactive-user redirection. A failed root discards partial results and uses the managed reader. Hidden components remain available for explicit key matching. The removal planner keeps distinct aliases and eliminates repeated names per provider. Uninstall commands still use the existing fresh lookup. The icon cache now avoids repeat file checks for the same theme and path and invalidates when resolution finishes.

All three roots matched across 985 registry entries, including the hidden-key set. Each sample alternated the readers over 11 measurements. Managed versus Rust medians were 19.164 vs 16.228 ms, 17.824 vs 15.171 ms and 18.953 vs 16.514 ms. These timings isolate desktop registry discovery. The 985 entries include hidden and duplicate software records.

Stage 11 evaluated two offscreen windows with a Portuguese search field and a selectable list of 300 synthetic names. Each loaded the list, filtered to 012, selected Aplicação 012 and restored all rows. One warmup pair was excluded. The four measured pairs alternated launch order. Time starts at process creation and ends after the interaction. CPU and memory were sampled about 300 ms later.

| Median | WinUI | Rust with Win32 |
|---|---:|---:|
| Launch through reset | 786.5 ms | 51.75 ms |
| Private memory | 95.96 MiB | 1.34 MiB |
| Working set | 168.44 MiB | 8.57 MiB |
| Process CPU time | 1015.6 ms | 31.25 ms |

Native Windows UI Automation confirmed named controls and value, selection and selection-item patterns on both. Both search fields and first items reported keyboard focus support. The WinUI list delegates focus to its items. The managed automation client initially reported generic panes for Win32. The native checker confirmed the patterns separately. Physical keyboard navigation, Narrator speech, resizing and high contrast remain untested.

Decision: keep WinUI in production. Rust merits a full-page prototype. The WinUI probe loads Winhance resources and waits for composition frames. The native example uses simpler controls and synchronous repaint. Neither runs the complete app. Do not extrapolate these figures to installed RAM or startup. See extras/InterfaceStudy, src/Winhance.Rust.Power/examples/interface_study.rs and artifacts/stages1011/results.csv. The comparison programs are excluded from the installer.

All 25 Rust and 133 selected infrastructure tests passed. The full UI suite passed 5,114 of 5,120 with the same six failures as stages 8 and 9. Four icon URI checks passed separately in an initialized WinUI host for both themes with and without siblings. The failing test-host cases, catalog snapshot and Explorer default remain open. No software was installed or removed in validation. Preferences retained the initial hash. Existing package warnings remain. Installer inputs matched the Release binaries. Installation and live app management remain unverified.

Local installer Downloads\Instalar_Winhance_Renafcampos27_Rust_10_11.exe has SHA-256 BF77662ABD4DB85EA3B8469288BF276F3EDFE7D118DA7B14494A9A4612295E44. No publication was performed.

References include [Windows registry enumeration](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regenumkeyexw) and [UI Automation control types](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-controltypesoverview).

### Rust stage 12 · Native window preview · 22 December 2026

The standalone Portuguese Rust/Win32 preview provides Visão geral, Energia, Processador and Ecrãs in one window. It opens in dark mode and has an in-memory light theme switch. Ctrl+1 through Ctrl+4 select pages. F5 or Atualizar requests a fresh Windows snapshot. Navigation and theme changes reuse the existing snapshot. Only installed plans appear. The preview has no setting writes, startup registration or tray takeover.

The feature-gated source is in src/Winhance.Rust.Power/src/shell. Run extras/Build-NativePreview.ps1 with the Windows SDK and Rust MSVC toolchain to reproduce the x64 build. The delivered Downloads/Winhance_Rust_Fase12_Preview.exe is 291,328 bytes with SHA-256 BE22AA604644233990C738BE3391C99709FFD357168FB6988946C2F966197F6B.

All 27 Rust tests passed. Offscreen checks covered both themes, compact layout at 125% scaling, page navigation, button labels and manual refresh. The delivered executable matched the installed plans, active minimum of 0% on both power sources and 1920 × 1080 at 144 Hz. It exited normally and the preferences checksum was unchanged during the check. A single sample showed 2,101,248 private bytes and a 10,301,440-byte working set. Physical keyboard navigation, Narrator and multiple monitors remain unverified. See artifacts/stage12/final-build.log, delivery.log and delivered.png.

Stage 13 is the editable Energy page with per-plan saving and verification. Continue using the installed application for editing until that work is complete.

### Rust stage 13 · Editable Energy preview · 22 December 2026

Run Downloads/Winhance_Rust_Fase13_Energia.exe directly. This standalone editor writes real Windows settings and shares UserPreferences.json with Winhance. Close the WinUI editor first to avoid concurrent editing. The existing Rust tray can stay open. The editor checks for preference changes before atomic replacement. This does not lock other processes out. The previous stage 12 executable remains read-only. The current extras/Build-NativePreview.ps1 builds stage 13.

Energia lists installed plans. Only assigned tray plans update the logon choice. The prior restore and reapply preferences remain in effect. Processador offers 11 settings where available. Choose Corrente, Bateria or Ambos and then a value. Mode names come from [PowerReadPossibleFriendlyName](https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powerreadpossiblefriendlyname). The editor validates the profile and uses the resident write, activation and verification routines. A failed preference save triggers a rollback attempt. Ecrãs lists compatible refresh rates for the current format. The existing resident handles plan-change Hz when present. Without it the editor applies the saved rates on its own plan changes. No polling. F5 refreshes the snapshot if a delayed tray change is not yet visible.

The x64 release is 610304 bytes. SHA-256 C9D75804C91D39824560B43E2870E34FD7C1CFB6B02DE8445F46F67663A8857B. All 45 test executions passed, including shared routines compiled in both binaries. The separate WINHANCE_TEST_COPY run used an isolated copy and fake power writes to verify 5 to 0, failed-save recovery, AC 10 and DC 0 after reopening, preservation of unrelated entries and rejection of stale saves. Offscreen checks of the delivered EXE found three plans, 11 settings and 1920 × 1080 at 144 Hz. Production preferences retained the original checksum. Evidence in artifacts/stage13/final-build.log and delivery.log.

Pending acceptance on hardware covers actual power writes, display switching, tray coordination and reboot. The editor does not replace the installed tray or register for startup. No installer or GitHub publication.

### Rust stage 14 · Integrated Energy and tray

Downloads/Winhance_Rust_Fase14.exe is a standalone x64 preview, 832000 bytes, SHA-256 CCE3F50B542EACE3B781DE2B4D9C8361376ACBCF11057A90FF7F1B773EFC9421. Rebuild using extras/Build-NativePreview.ps1. The shared resident/runtime.rs retains the WinUI handover for the old binary. The native executable starts a separate instance of itself for the tray. Close the editor to release its process. Double-click the icon to reopen. Exit from the tray to close both. Exit the old resident first because they share the singleton.

Definições offers Windows sign-in registration for the current account, three configurable tray shortcuts and versioned JSON export/import of power and refresh profiles only. Import replaces matching profile groups and retains unrelated preferences. Reactivate the plan for saved settings. Numeric entries and the slider use Aplicar to commit one edit. Startup uses the [Windows Run key](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys) with the quoted executable path and --native-logon. Keep the executable in a stable folder. Disable the previous Winhance startup entry before registering this build. The existing Winhance.lnk starts an older scheduled task. No production startup or installation changes were made.

The final build ran 51 test cases across three suites including shared tests. The packaged test run exercised the real slider resource, zero, 10 and invalid 101, plus isolated profile roundtrips. The delivered EXE opened twice from a simulated tray double-click and the editor exited independently each time. The tray then exited normally. Live preferences checksum stayed unchanged. See artifacts/stage14/final-build.log, packaged-tests.log and lifecycle.log. Three editor-only offscreen samples gave median input-idle times of 162 ms for stage 13 and 128 ms for stage 14. Runs varied and this excludes tray startup. Stage 14 editor working set was around 11.7 MiB versus 10.7 MiB for stage 13. Tray alone used 2629632 private bytes, 12218368 working-set bytes and zero measurable CPU time over three idle seconds. No full WinUI benchmark or speed claim.

Outstanding acceptance includes real plan and refresh writes, file picker interaction, startup registration and reboot on hardware. No production replacement or publishing.

### Rust stage 15 · Energy editor and per-user installer

The default Energia view is a scrollable list. Processador and Ecrãs jump to sections of the same view. Edit percentages with Enter or focus loss, cancel with Escape, or use the existing slider. The editor uses [EN_KILLFOCUS](https://learn.microsoft.com/en-us/windows/win32/controls/en-killfocus) and discards a pending edit if its row is reassigned to another plan or field. Eleven CPU settings and four timeout menus appear where supported. Select a plan row to choose an available screen rate. Inactive plans save it for later. The row lists distinct saved Hz, while the screen section reports the actual snapshot. Definições can recover matching profiles from UserPreferences.json.bak and open the renafcampos27 GitHub releases page on demand. No automatic update checks.

Build with extras/Build-NativePreview.ps1 then compile extras/Winhance.Energy.iss with Inno Setup 6 (tested with 6.7.4). The installer uses a dedicated per-user directory and the existing shared preferences. The startup task is selected by default. It moves the recognized old scheduled-task shortcut to LocalAppData/Winhance/EnergyStartup/Previous.lnk and verifies the new Run entry. Uninstall restores the saved shortcut if its original location is free. The earlier application and scheduled task remain installed. Exit both editor and tray before installation. This preview covers energy management only.

Downloads binaries verified against artifacts/stage15
- Winhance_Rust_Fase15.exe, 869376 bytes, SHA-256 801FF2ABD514A253162BD7737FE850D1B8C5668FD6DE1D999D23EDFBAF7276E0
- Instalar_Winhance_Rust_Fase15.exe, 2393641 bytes, SHA-256 87D3840418D271AAD5C18A68CF202351E7E38D13E8E6AE5F8D43BE8DAFC46C4B

52 test executions across 3 suites, including shared cases. Repeated the shell suite against the packaged slider and an isolated preference copy. Offscreen checks covered both themes, scroll, section navigation and simulated blur without hardware writes. A separate setup build redirected installation, startup, shortcut and registry paths to isolated locations. Install verified the executable hash and the test registration. Uninstall removed it and restored the copied shortcut byte for byte. The delivered editor opened and exited twice from the tray. The tray used 2768896 private bytes and zero measurable CPU time over three idle seconds. One editor startup sample took 253 ms vs 170 ms for stage 14, insufficient to conclude a change in speed. See final-build.log, packaged-tests.log, migration.log, lifecycle.log, editor.log, test2.png and test5.png under artifacts/stage15. Live startup, preferences and power settings left untouched. Physical reboot and real hardware writes remain unverified.

### Rust stage 16 · Energy verification and responsiveness

Build with extras/Build-NativePreview.ps1 and compile extras/Winhance.Energy.iss using Inno Setup 6. The native shell now groups plans, processor settings, timers and screens in collapsible sections. Percentage inputs are created on demand. On successful CPU edits the editor updates both sources for the affected field using Windows power reads. A changed plan or failed read triggers a full snapshot. The overview checks CPU minimum, maximum and minimum active cores. Definições → Comparar planos e verificar valores no Windows reads the supported fields for each installed scheme and groups AC/DC discrepancies by setting. It lists saved Hz without querying the display. This is a point-in-time comparison. It cannot identify which application changed a value.

On this PC the read-only report and powercfg /qh both showed Poupança de energia with PROCTHROTTLEMIN at 5% and CPMINCORES at 100% on both power sources. Both saved values were 0%. To explicitly apply a whole saved profile, select its plan and choose Ativar e reaplicar valores de energia guardados. This activates the plan and verifies the power entries. The global automatic reapply preference is unchanged. No live correction was performed during testing.

A missing active plan at startup now receives at most three delayed reads. Existing bounded display retries still end after confirmation. No continuous polling. Invalid profile containers can fall back to a valid backup. When the fallback is in use, the local recovery action offers full restoration with preservation of the damaged original.

Seven alternating editor-only launches per version, 15 simulated focus-loss edits per launch. Median time to input-idle 211.61 ms → 177.69 ms. Median of average simulated edit refresh times 35.206 ms → 11.157 ms. This excludes real writes. After those edits median private bytes were 3203072 → 3026944. Launch samples varied, including a separate delivery check of 225 ms → 234 ms. No consistent startup or total RAM gain established. Tray-only sample 2633728 private bytes, 12156928 working set, no CPU time recorded over three seconds. See artifacts/stage16/benchmark.log and lifecycle.log.

59 test executions including repeated shared routines. Shell tests rerun with the packaged slider and an isolated preference copy. Offscreen checks at 120 DPI covered three widths, Page Up/Down, F5 and folding. Comparison resource and real read-only report verified separately. Two tray reopen cycles passed. Isolated installer test redirected paths and registry, migrated a copied legacy shortcut and restored its bytes on uninstall. See final-build.log, packaged-tests.log, keyboard.log, editor.log, migration.log and setup.log. Physical reboot, monitor transitions, keyboard-only full traversal, in-place upgrade of a live installation and actual power writes remain unverified.

Verified files in Downloads
- Winhance_Rust_Fase16.exe, 911360 bytes, SHA-256 C806139195F83504DA8DFE15D779091496419C46EE64129F08BBFE531AB2898A
- Instalar_Winhance_Rust_Fase16.exe, 2409325 bytes, SHA-256 E09BE74477B51B6EC69FEF16AEB4DE8F6AA86E6F0BF712083713838013888186

### Rust stage 17 · Power profile integrity and management

The plan menu includes Reparar CPU sem mudar de plano, Editar sem ativar for inactive plans and Gerir plano. Repair uses the stored processor entries for the selected GUID. Dormant writes read back each change and attempt rollback if a write or preference commit fails. No plan activation is requested for dormant edits. The new-plan command uses the selected Windows scheme as its template. Duplicate also copies the saved Winhance CPU, timer and display profiles to the new GUID. Rename and copy use [PowerWriteFriendlyName](https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powerwritefriendlyname) and [PowerDuplicateScheme](https://learn.microsoft.com/en-us/windows/win32/api/powrprof/nf-powrprof-powerduplicatescheme). Individual JSON export preserves stored choices and fills missing supported values from the Windows scheme. Import uses the existing profile importer and original GUIDs. These are energy profiles, not Windows .pow archives.

Automatic checks respect ReapplySavedPowerValues. The native tray schedules a CPU check 12 seconds after sign-in processing and 6 seconds after a plan change or active edit. A new event replaces the pending check. If a repair is required a read-only follow-up runs after 4 seconds. It reports recurring drift and stops. A busy tray may defer work. CPU checks do not poll display rates. The comparison tool checks a limited list of process names on demand and cannot establish causation. A shared mutex serializes phase 17 power edits and audits.

Read-only Windows inspection found minimum processor state 5% and minimum active cores 100% in Poupança de energia on both AC and DC, with all four saved at 0%. No live repair or production installation was performed. 69 test executions across three suites including shared cases. Repeated 42 editor tests with the packaged build and preferences fixture. Four simulated writes corrected the saved values without activating the plan. Tests also cover rollback, second reset, menu choices, independent exports and copied display settings. The isolated upgrade test used versioned binaries and redirected test setup scripts with separate window identifiers, registry keys, copied shortcut and installation directory. Uninstall restored the copied shortcut. Real sign-in, actual writes, rename/duplication on Windows and long-term retention still require hardware acceptance.

Eleven alternating launches per build yielded median input-idle times of 70.47 ms for phase 16 and 65.58 ms for phase 17. Timings vary. A concurrent display query experiment did not show a reliable benefit and was dropped. Only selected and saved mode names are loaded initially. The full menu is read on demand. A parity test verified the displayed choices. The preliminary lazy-test.log labels 16 and 17 refer to earlier and later phase 17 builds. Use benchmark.log for the final comparison.

Build with extras/Build-NativePreview.ps1 and extras/Winhance.Energy.iss (Inno Setup). Evidence under artifacts/stage17 includes build.log, packaged-tests.log, benchmark.log, upgrade.log and delivery.log. Verified Downloads copies
- Winhance_Rust_Fase17.exe, SHA-256 B7D1ED3421B4D76406F15725AF8B1C785AEAD115B00214EE82693ABBFCC9D9B3
- Instalar_Winhance_Rust_Fase17.exe, SHA-256 7C479BF73C6B88642E05B116A3B6456094E02BBDFCB35B9EFC5AC6AD5065337D


### Rust stage 18 · Automatic plan rules · 23 December 2026

Definições → Automação dos planos holds optional rules, off by default, stored as PowerAutomationV1 in UserPreferences.json. Low battery has priority over apps, and apps over the charger. The first running app in the list wins. Low battery ends when charging or 3 points above the chosen level. The tray reacts to Windows notifications for the charger, battery percentage, foreground window and process exit. Configured apps already open are found when rules load and on each evaluation. No timer runs while idle.

Rules act on changes only. A manual plan choice stays until the next charger or app event and is not undone when a game closes. Unplugging during a game takes effect after it closes. Automatic changes never update LastSelectedPowerPlanGuid, so sign-in still restores the user's choice. Saved CPU values and refresh rates follow the activated plan through the existing routines. Failed changes are tried up to three times and then reported.

The tray menu can pause automation for one hour or until resumed. The tooltip shows the active plan and the rule that selected it. After sleep the tray compares the active plan with the one before suspension and schedules the existing CPU and display checks. A plan changed during sleep is logged and left alone.

ProgramData/Winhance/ChangeHistory.txt is read-only for standard users, so the unelevated tray has silently failed to log since stage 14. Plan changes, corrections and automation now also go to LocalAppData/Winhance/EnergyHistory.txt, rotated at 256 KB. Definições → Abrir histórico de energia opens it.

95 test executions passed across three suites, including shared cases. One test follows a real process through opening, pausing, closing and sleep events with a rule for the plan already active, so Windows is not changed. In two samples per build the idle tray used 2.2–2.6 MB private memory for both 17 and 18, with no CPU time recorded over four seconds. An isolated setup test upgraded 16 to 18 and restored the shortcut on uninstall. It used the build before a final footer text correction. See artifacts/stage18.

Not verified on hardware: real automatic switches, unplugging, an actual game, sleep and resume, sign-in. Apps shown through ApplicationFrameHost (some Store apps) are not detected when opened. The installed version during this work was stage 16. A read-only check found Poupança de energia still at 5% minimum CPU and 100% minimum active cores, with 0% saved for both, before the repair below.

With approval, the stage 17 repair routine then ran once on this PC for the inactive Poupança de energia plan. Windows accepted all four values at 0%. A full powercfg /qh comparison showed no other change, the active plan stayed the same and a second run found nothing to repair. The values were still 0% about 20 seconds later. Retention after activating the plan and after a restart remains unverified. See saver-before.txt and saver-after.txt in artifacts/stage18.

Build with extras/Build-NativePreview.ps1 and extras/Winhance.Energy.iss. Copies in Downloads
- Winhance_Rust_Fase18.exe, SHA-256 98BC555AB2275919D0CA9F08F710E2E99C093464B177005F13F42B216F9EAC2E
- Instalar_Winhance_Rust_Fase18.exe, SHA-256 045AEDFF6787F247F54281E8999146CFC9AA787850CE69C95D107279CD77A573


### Rust stage 19 · Interface organised like the original · 23 December 2026

The native window follows the original Winhance layout. A narrow sidebar opens separate pages for Planos, Energia, Processador, Ecrãs, Automação and Definições, with Mais at the bottom. Settings appear in grouped cards with an icon, description, status labels and visible controls. Every value field has the same width so AC and battery columns line up. Popup-only options from stage 18 moved to pages. A plan picker selects which plan to edit, including inactive ones, without activating it.

Energia and Processador now cover the 41 power settings of the original where the PC supports them, up from 15. extras/export_rust_power_catalog.py builds src/shell/catalog.json from the C# definitions and Portuguese texts. Rerun it after changing those definitions. The six registry-based options on the original Power page, such as hibernation and fast startup, need administrator rights and are not included.

Text contrast is tested at 4.5:1 or higher in both themes. Off-screen checks covered every page: all controls had an accessible name, role and tab stop, search filtered both pages, an out-of-range number returned to the confirmed value, and 24 page changes left GDI and window handles unchanged. A layout test checks widths from 600 to 1800 at four scales. The phase 18 tray was running, so the test that creates a tray icon skipped itself. That code only changed the window class it notifies.

Not verified: editing a value through the new controls on real hardware, a physical keyboard pass and Narrator speech. Dark popup menus use undocumented uxtheme exports and fall back to light menus. See artifacts/stage19 for logs, interact.py and captures.

Copies in Downloads
- Winhance_Rust_Fase19.exe, SHA-256 2B699DFD9DCAE1B85954EDACB1B747561F1CAA253ED1DF8A29965AFDAC9E3A7E
- Instalar_Winhance_Rust_Fase19.exe, SHA-256 6950888A0D84C1F0F43DA45C9F6DF740A86FD1779791301EB984E8F34EE7BE04

### Rust stage 20 · Energy page completed · 23 December 2026

The six registry-based options of the original Power page are now in the native window: hibernation, fast startup, power throttling and the Hibernate, Lock and Sleep entries of the Start menu. They apply to the whole PC, so their cards say Todos os planos. src/shell/system.rs reads them without rights. A change starts the same program with --system-option through the Windows permission prompt. That process accepts only the six known names with on or off, writes one option, reads it back and exits. The window then reads the value again.

Fast startup differs from the original on purpose. The original shows a missing HiberbootEnabled value as on. On the test PC the value is missing, powercfg reports fast startup as disabled and Kernel-Boot event 27 shows full boots. The native window therefore shows it as off and writes 1 to turn it on. Hibernation follows the real hibernation file. Fast startup and the Hibernate entry are blocked while hibernation is off.

Checked: 104 Rust test runs passed (7, 31 and 66). The off-screen interaction test passed on every page. An upgrade from 19 to 20 and an uninstall passed in an isolated folder and key. Without administrator rights every write was refused. One real value was edited through the window: battery reserve level in the inactive plan Elevado desempenho went from 7 to 8 and back to 7. The full powercfg dump of all plans was identical afterwards, and only the profile save date changed in the preferences.

Not verified: accepting the Windows permission prompt and changing any of the six options for real, a physical keyboard pass and Narrator speech. See artifacts/stage20 for logs, real.py, upgrade.py and captures.

Copies in Downloads
- Winhance_Rust_Fase20.exe, SHA-256 374415F2B0639F6794852077D2DA57FC20EFD0A42AA0C043BA93C0B56D957D3F
- Instalar_Winhance_Rust_Fase20.exe, SHA-256 0BAE53F09FECA145D9E22B3564EA77CD0D5CC72CDF366D59E72EFC900E6F4158

### Rust stages 21 to 23 · Privacy, Customize and Apps · 23 December 2026

Three pages follow the original areas and share one native window.
- Stage 21, Privacidade: 93 options in the original, split into Windows and Inteligência artificial.
- Stage 22, Personalizar: 127 options in the original, split into Explorador, Barra de tarefas, Menu Iniciar and Tema.
- Stage 23, Aplicações: 56 Windows apps, 17 Windows features and 192 other apps.
Only the options that fit the Windows version are shown, 200 of 220 on the test PC.

extras/DefinitionDump writes the C# definitions as JSON. export_rust_options.py and export_rust_apps.py turn them into src/shell/tweaks.json and apps.json. Each option state becomes a list of registry steps, so the native window runs no scripts for them. src/shell/tweaks.rs reads and writes the options. src/shell/software.rs detects, installs and removes apps.

Options in the user's own keys are written directly. The others start the program again with --option through the Windows permission prompt. That process accepts only options and states from the embedded list, and writes personal keys for the person who asked. Windows apps are removed for all accounts through --app. Features use DISM. Other apps use winget. Every change is read back and recorded in OptionsHistory.txt.

Differences from the original
- Explorer is not closed after each change. A button restarts it when needed.
- Descriptions that contradicted the switch position were rewritten.
- Visual C++ 2015-2022 is detected under its new name, v14.
- Not included: the three layout cleaning actions, removal of Edge and App Installer, the scheduled script that removes apps again, bulk recommended settings, and the Gaming, Update, Sound and remaining Notification options.

Checked: 118 Rust test runs passed (7, 31 and 80). One test wrote every state of all 220 options with the real registry code below a separate test key and read each one back. On the test PC the current state of all 200 options matched the original C# services. The off-screen test covered 15 pages and tabs: names, roles, tab stops, and stable window and GDI handles. An upgrade from 20 to 23 and an uninstall passed in an isolated folder and key. Without administrator rights the second process refused every request.

Not verified: any change to real Windows options from these pages, accepting the permission prompt, restarting Explorer, and installing or removing an app or feature. See artifacts/stage23 for logs and captures.

Copies in Downloads
- Winhance_Rust_Fase23.exe, SHA-256 B7E4D1218F9ED5738A101612D55F475576C2EC4FF8567A73BA04396F491576D8
- Instalar_Winhance_Rust_Fase23.exe, SHA-256 A66D9D166411DCBCF32E1B8DAEA7449E359A4319752E05CB4E053183435A9AA3

### Rust stage 23.1 · Click and focus fixes · 23 December 2026

Causes found by pressing and releasing on the off-screen window, before and after the change.
- A message above the cards moved them by 48 units after each change, so the next click hit another option. Messages now use the space below the cards.
- Clicking a control near the upper or lower edge scrolled the page between press and release, and the click was lost. Only the keyboard scrolls to a control now.
- Every switch in Privacidade and Personalizar rebuilt all controls of the page and lost the focus. Each control now keeps its window.
- A second click on a list button opened its menu again. It now closes it.
- Unavailable controls looked available. They are now grey.
- The search box kept its text after changing tab. An old error message made the first click on Close do nothing.
- Focus returns to the same control after a dialog, a permission prompt or another window. Holding Enter counts as one press.
- One click on the tray icon, or a click on its notification, opens the window. Two starts at the same moment give one window.
- Small touchpad steps are no longer dropped, and other programs are told about a change in the background.

Checked: 121 Rust test runs passed (7, 32 and 82). artifacts/stage23.1/clicks.py passed 11 of 11 checks, against 3 of 11 with the stage 23 code. The 15 pages and tabs, refusal without administrator rights, an isolated upgrade from 23 to 23.1 and an uninstall also passed.

Not verified: a physical mouse, touchpad and keyboard, a real click on the tray icon, focus after a real permission prompt, and real changes from the pages of stages 21 to 23.

Copies in Downloads
- Winhance_Rust_Fase23.1.exe, SHA-256 3F5622939147F614A87407170B85A107A3120CD678BF57AD4C9212DAEE68247C
- Instalar_Winhance_Rust_Fase23.1.exe, SHA-256 D8FAA37DF76EB3419338D9B6DAA8A28DD104D6C7E7A91C51D0A62989DFD367B6

### Rust stage 23.2 · Refresh rate changes · 25 December 2026

The tray reported that Windows rejected 60 Hz with code -5. Windows was never asked. It returns display modes with a record size of 188 bytes, and src/display.rs accepted only 220, so every rate change failed on every screen. Both sizes are accepted now. The remaining English messages of the display and power code are in Portuguese.

Checked: examples/display_probe.rs asks the driver with CDS_TEST, which changes nothing. Before the fix both connected screens returned -5 for 60 and 144 Hz. Now all four return 0. A test covers the record sizes and asks for the current rate of every connected screen. Rust tests, clicks, pages, refusals and an isolated upgrade from 23.1 were repeated, see artifacts/stage23.2.

Twice, a test window of an earlier 23.2 build disappeared but its process took more than five seconds to end after a list had been open. More than 100 further closes per version did not repeat it and the cause is unknown. The code that skips the second click on a list now passes on a pending request to quit.

Not verified: a real switch between 144 and 60 Hz.

Copies in Downloads
- Winhance_Rust_Fase23.2.exe, SHA-256 0B509C6F2357EE53DA92F806C057E141AD62DC8A78DAABC1FE6F5563020B73BE
- Instalar_Winhance_Rust_Fase23.2.exe, SHA-256 EFF923BC130584FD5A2BE6C341CF3F9BFE2C0DBA9CEFB70E5AC1BAA960C185E2

### Rust stage 23.3 · Speed and installer · 25 December 2026

- Page changes and searches reuse the existing Windows controls and move them in one step. Unchanged fonts, states and positions are skipped.
- Each screen is listed once per reading instead of once more for every screen. Screens, Windows options and power values are read side by side.
- Repeated search and refresh commands that are still waiting run once.
- The installer asks Winhance to close and waits up to five seconds for each window. If it stays open, nothing is installed.
- The installed program is now always Winhance_Energia.exe. Earlier versions in the folder are removed, except one that Windows still starts. Pinned shortcuts to an old file name have to be pinned once more.

Measured with artifacts/stage23.3/compare.py: test builds of 23.2 and 23.3 in turns, times taken inside the program with drawing included. Medians on this PC, with other programs open:
- Start: 141 to 113 ms.
- Opening Energia, Processador, Privacidade and Personalizar: 126 to 48 ms.
- One key in the search box: 109 to 49 ms, worst case 414 to 187 ms.
- F5: 174 to 115 ms.
Memory did not change in a meaningful way. measure.py stops its clock too early, so its page, search and F5 times are not evidence.

Checked: 123 Rust tests, 11 of 11 click checks, 15 pages and tabs, 14 of 14 installer checks in a test folder and key, and refusals without administrator rights. reuse.py compared 110 visits after random searches and page changes with freshly opened pages and found no difference. It caught a wrong spoken name in reused fields during this work.

Not verified: the new installer over the real installation, and Narrator speech.

Copies in Downloads
- Winhance_Rust_Fase23.3.exe, SHA-256 F093F7A9EAA69CF4144131AA6CF911A27A96405AD4527DBAF5BEF09BF6ADBDF3
- Instalar_Winhance_Rust_Fase23.3.exe, SHA-256 0D8DCE5DEA7A7E10229621ACE915A41825216CC573812F271DAC5DF38B17D9EB

### Rust stage 24 · Performance and system · 25 December 2026

A new page, Sistema, holds the rest of the original Optimize area: 144 options in seven tabs. Jogos has 41, Serviços 37, Tarefas 17, Efeitos 18, Atualizações 12, Som 7 and Notificações 12. The test PC shows 143. Services, tasks and devices that a PC does not have are left out.

src/shell/tweaks.rs now also writes values for every network adapter or monitor, parts of a text value, scheduled tasks and service start types. src/shell/tasks.rs talks to the Task Scheduler and the service manager. A service that is missing is never created.

- Windows hides some scheduled tasks from people without administrator rights. Those cards say Desconhecido until a change through the permission prompt has been confirmed, and only until Winhance closes.
- Choices that the original marks as risky ask first. So does turning off memory integrity or virtualization-based security.
- Changing one visual effect sets the preset to Personalizado, as in the original.

Differences from the original
- Not included: the DNS server choice, the touch keyboard service and restore points. The original runs scripts for them, and one renames a Windows system file.
- Windows Update cannot be turned off completely. The original already refuses this. The other modes write the same policy values. They start a disabled update service again, but do not touch services that work or the update tasks.
- After turning notifications off, sign in again or restart. The original restarts a service.

Checked: 128 Rust test runs passed (9, 32 and 87). They write and read back every registry state of all options below a test key. On the test PC all 327 options that the original C# services can read gave the same state, apart from two that only show Personalizado differently. A scheduled task made for the check was turned off and on, and removed. The click, page, reuse, installer and refusal checks passed on 22 pages and tabs. Reading everything still takes about 28 ms.

Not verified: any change to real Windows options from this page, changes to protected tasks or services with administrator rights, and the confirmation question on screen. See artifacts/stage24.

Copies in Downloads
- Winhance_Rust_Fase24.exe, SHA-256 530D9CDC7F4FBBA96AFFCC7DD695AB0E577DEACE0CD382375FAC02E84407BA1A
- Instalar_Winhance_Rust_Fase24.exe, SHA-256 D61063761625C148A8452981B4637A40C7E2476C89116EFA8342D6C0C3AF31DF

### Rust stage 25 · Function keys · 26 December 2026

A new page, Teclas, lets the person choose what F1 to F12 do: 18 fixed actions, any .exe file, or the original key. One button sets a laptop layout and another one restores every key. The choices are saved in the preferences as FunctionKeysV1.

src/resident/keys.rs runs in the tray process, so the keys work with the window closed. F1 to F11 are ordinary Windows hotkeys. Combinations with Ctrl, Alt, Shift or Windows keep their meaning. Windows reserves F12, so that key and the locked Windows key use a keyboard filter. The filter is installed only while one of them needs it, looks at those keys only and stores nothing. A key that another program already uses is reported and left alone.

Brightness uses the display driver of the built-in screen. Other screens are not changed.

Checked: 142 Rust test runs passed (9, 39 and 94). They cover saving, taking and returning a real key, a refused key, the decisions of the filter, and a sent key that arrives as a hotkey. The built-in screen accepted its current brightness, so nothing changed. The click, page, reuse, installer and refusal checks passed on 23 pages and tabs. The click test now activates its window before each press, as Windows does. Without that, a click was lost when another program had come to the front.

Not verified: pressing the real keys, each action, F12 and the Windows key lock with a physical keyboard, the touchpad switch, and keys that a laptop handles by itself. F12 does not reach the filter while a program with administrator rights is in front.

Copies in Downloads
- Winhance_Rust_Fase25.exe, SHA-256 1531106E4CD3D660792F8E885E6F45D63CD6640A87B6A2838090240B0D332448
- Instalar_Winhance_Rust_Fase25.exe, SHA-256 2E15AC69ED5E6DBD4A5BFC3AC138C9F15E9496EBA4857FF5C8EA22BA3D88A329

### Rust stage 25.1 · More reliable function keys · 26 December 2026

On the test laptop, F4 was set to the next plan and F10 to Claude. A log of function keys showed that both keys reach Windows. The first two of four F4 presses did nothing. The later ones changed the plan in the right order. The cause of the two lost presses was not proven, because nothing recorded them.

- A key that another program has for a moment is asked for again after 1.5 seconds, and later every 30 seconds. Before, it stayed lost until the choice changed.
- A key press for the next plan waits while Winhance is busy. Before, it was ignored.
- Preferences that cannot be read at the start are read again.
- Claude: an open window is now brought to the front by Winhance itself. Before, the request was accepted but the window stayed behind.
- Windows sometimes has no answer for the active plan for a moment. This left a page empty in 1 of 75 test runs. The question is now repeated for up to 150 ms.
- The page shows the last key that arrived. The energy history says when a key chose the plan.

Checked: 144 Rust test runs passed (9, 40 and 95). The window tests ran 70 times in a row without a failure. The click, page, reuse, installer and refusal checks passed.

Not verified: the new version with the physical keys, and Claude coming to the front.

Copies in Downloads
- Winhance_Rust_Fase25.1.exe, SHA-256 BB53942028191D7BF793E02330294CF3C9F44B028E6DDA058C938EF1E951B748
- Instalar_Winhance_Rust_Fase25.1.exe, SHA-256 89B3B8123A4C8F307EEA16C7E46CE01215437B5EE40D01AF16598AAF9E407053

### Rust stage 26 · Power checks, reliable saves and portable profiles · 27 December 2026

- A charger or battery transition schedules a delayed CPU check for the current plan. A correction gets one follow-up check. No recurring display checks were introduced.
- The tray and main window verify plan changes through the same code. A failed preference save triggers rollback. A burst of F4 events during a busy operation now selects the expected final plan.
- **Definições → Cópia para outro PC** can include the three shortcuts, function keys and automation. Confirm the plan mapping on import. Imported keys and automation remain off until reviewed. Legacy energy backups still import.
- The lock-screen tips option restores its two registry values on failure and reports a conflict. The window warns when both preferences and backup cannot be read.

[Verification and limits](artifacts/stage26/VERIFICATION.md) · [SHA-256](artifacts/stage26/SHA256.txt)

149 selected Rust test executions, eight simulation scenarios and 72 repeats, 23 off-screen views and 14 isolated installer checks passed. Real power-source changes, a physical keyboard, reboot and a second PC remain unverified. Phase 25 was left installed for the local comparison.

Copies in Downloads
- Instalar_Winhance_Rust_Fase26.exe, SHA-256 3C3449548E3F5585C74E7B517CAF933736A29E5F955DBAF1C5667FCECBA139B4
- Winhance_Rust_Fase26.exe, SHA-256 95ACA5C48125B86C0DC79A2CA797FECA60F3F87AC8BACA0B135C84B04C7EF109
- Winhance_Rust_Fase26_Source.zip, SHA-256 746C3AF082152FCBDF13DE24E6B7AF599E93705C10C859441BBD6D394A7CC15E

### Rust stage 26.1 · Design, wording and interaction review · 27 December 2026

Every page was photographed off screen in four ways (dark, light, the smallest window and a wide one, 584 pictures with the position of every control) and read for faults. Each fault was then reproduced with a check before it was fixed.

Faults that were confirmed and fixed
- Lists lost their right border on screens scaled to 125%. Half of the lists on the power page were affected (6 of 12 checked). A size of 237 pixels became 190 units and then 238 pixels, one more than the control has.
- The scroll bar of Windows drew a dark band through the rounded surface on every long page. The page now draws its own slim thumb. It can be dragged, a press above or below it moves one page, and it gets wider while it is held. The scroll bar of Windows still exists outside the visible part, so other programs find the position as before.
- The window icon had one 256 pixel picture, which Windows shrank badly for the title bar. The icon now has eight sizes.
- 15 of 863 list values were cut with "…", for example "Eficiente agressivo no garantido". Lists now grow with their value up to a limit. Four very long values still do not fit and show all of their text in a hint.
- Picture buttons (star, arrow, "…", close) had no visible explanation. They now show a hint, and so does any list or button whose text is cut.
- In the smallest window the title "Aplicações e funcionalidades" was cut and the navigation pictures touched the labels above them.
- Buttons below each other had different widths (Definições, Aplicações). The labels (pills) were sized by counting letters and are now measured.
- A message at the bottom that did not fit lost its end. It now takes two smaller lines.
- 310 texts: Brazilian words ("Exibe", "Padrão", "Compartilhar", "Controle se"), "400ms" without a space, and titles that mixed two styles of capital letters. `extras/polish_rust_texts.py` applies this after the lists are exported, and a test fails if it is forgotten.
- Cards stay under the title in wide windows instead of moving to the middle, and may be 1200 units wide.
- New keys: Ctrl+F goes to the search box, Ctrl+Home and Ctrl+End to the top and the end of the page. An empty search result says that Esc clears it.

A fault that the fixes caused and the checks caught
- The wider lists left the card in the smallest window on five power settings. They now give up width there. A unit test covers it.
- Hints first cost half as much processor time again on every resize (about 25 ms against 15 ms), because Windows listened to every message of every button. The window now tells the hint window only about pointer moves, and the cost is back to what it was.

False alarms
- Speed and memory: start, page change, resize, repaint and scroll were measured before any change and were already fast (115 ms to start, 6 to 10 ms per resize, 6 to 7 MB of private memory on a quiet PC). Nothing was changed for speed.
- "A verificar..." looked like three full stops. The text already uses the single character "…".
- The dark square behind the rocket in the light title bar belongs to the original artwork, which has no transparent parts. It was left as it is.

Not changed
- The words "digitação" and "configuração", the repeated "Desconhecido" label on scheduled tasks, and the names of the screens ("Generic PnP Monitor · 1").

Checked: 163 Rust test runs passed (9, 44 and 110, with 5 new tests; two of them were seen to fail without their fix). 27 window checks, 11 click checks, 79 revisited pages with no difference, 584 pictures with no control outside its card or over another one, 14 isolated installer checks. No folder name of this PC is in the program.

Not verified: a hint opening under the real pointer and its colours, the thumb getting wider when the pointer is only over it, and dragging with a real mouse. These need the pointer, which was not moved because the PC was in use. Scales other than 125% were checked by calculation only. Changing real options, the tray and the function keys were not part of this stage. The timing comparison was made while a game was running, so it compares processor time and not seconds.

Copies in Downloads
- Winhance_Rust_Fase26.1.exe, SHA-256 C8A1D9EBA7A44B114FA1F745B936ACD9CF61E51F4CDB6E86E0FA10A856DE8605
- Instalar_Winhance_Rust_Fase26.1.exe, SHA-256 CF33C3CB3442407D87C832FA0FB6CA40493C8FD24C81B60FBE1B7024014B8847

### Rust stage 27 · Active plan CPU minimum and core parking · 28 December 2026

Windows reported 5% against a saved 0% for the CPU minimum in Equilibrado and Poupança de energia. Core parking in the latter was 100% against 0%. Each difference affected AC and battery. The source of the changes is unknown.

- With **Manter os valores guardados** enabled, the native tray monitors the two minimum settings of the active plan using Windows notifications. It coalesces changes, verifies the active GUID, reloads the saved targets and checks the result after four seconds. It pauses on failed confirmation or continuing drift after two corrections in a minute. No new display checks or periodic CPU reads were added.
- Plan activation can recover from two verified resets of a saved zero. If the third verification still fails, the transaction attempts to restore the prior plan. Plan and processor views show saved and Windows values separately.
- Restore the static runtime requested by the Rust project when applying path remapping. The extracted ZIP produced the same program code and resources. The build script skips six machine-interactive test names by default.

Before packaging, the selected 160 Rust test executions passed twice. The 29 isolated scenarios and 37 repeats covered real Windows notifications and timers with simulated power operations. The exact release passed 23 off-screen UI checks. All 14 isolated setup checks passed before the final build. [Detailed evidence and limits](artifacts/stage27/VERIFICATION.md).

The release was generated without installation. The existing preferences, startup entry, installed executable, backup and 222 measured power settings were unchanged. A real reboot and external overwrites on this laptop still need device confirmation.

Copies in Downloads
- Instalar_Winhance_Rust_Fase27.exe, SHA-256 9B5DC38B90D0F1D872CA01864290BD7643654D8BB9324B2377E974255E0B0801
- Winhance_Rust_Fase27.exe, SHA-256 CC27E7CC69C7BB6FD9E954C8A2951EE117C3BC55CF545ED4BB061863E6CBC08A
- Winhance_Rust_Fase27_Source.zip, SHA-256 B573B4CD677842A4F4BEFBA9973D176FD4F1767D1E8EEC3F4961C850DAC973C0

### Rust stage 27.1 · Every screen scale checked, three additions and two faults fixed · 28 December 2026

What is new
- **Mostrar** on Privacidade, Sistema and Personalizar: all options, only those away from the recommendation, or only those changed from what Windows starts with. A narrow window shows the choice as a picture button. Another page starts with all options again.
- The window opens with the size and place it had when it was closed, also maximised. A screen that is gone or a damaged entry gives the usual centred window. The entry is in the registry key that the installer already removes.
- Keys: Ctrl+Tab and Ctrl+Shift+Tab go through the sections of a page, Ctrl+comma opens Definições, F1 lists every key. The list is also in the Mais menu.

Faults found by the new checks and fixed
- The least height of the window was 640 units on every screen. On 1080 lines scaled to 175%, or 768 lines at 125%, that is taller than the screen, so the lower part could not be reached. The least size now never exceeds the screen and the navigation closes up further.
- Page Down followed by Page Up left the page one pixel lower at 150%, and small steps did the same at 125%. Halves were rounded one way only. Up and down now cover the same distance.

What was checked, and how
- The window can now be drawn off screen at another scale (`--dpi=`, checks only). 940 screens with the place of every control at 100, 125, 150 and 175%, in the smallest window and in the light theme: no control outside its card or over another one. 27 window checks pass at each of the four scales.
- 32 checks of what is new pass at each of the four scales. They press every key that the F1 list promises.
- With the real pointer, while the PC was idle: a hint opens over a picture button, is dark, and says what the button does. A list whose text fits shows none. The scroll thumb goes from 4 to 8 pixels under the pointer and back. These were open since stage 26.1.
- 165 Rust test runs passed (8, 43 and 114), 5 of them new. Two of the new tests guard a rule that can be written wrongly (the short lists, and the equal distance up and down). Each was run against the wrong rule first and failed there. 11 click checks, 78 revisited pages without a difference, 14 isolated installer checks.
- Cost: processor cycles per operation against stage 27, eight alternating rounds: repaint -8%, resize +3%, scroll +1%, page change 0%. That is no measurable change. Times in milliseconds were not usable because the PC was in use.

Seen and not explained
- In one loop of 29 repeats, Enter in a number field opened the first page 5 times. 211 later repeats of the same steps were all right, also with a change arriving from outside in the middle. Once in 60 runs the hidden test window became the window that receives the real keyboard, which would explain it. That is likely, not proven. The checks now give the keyboard back at once.
- One of seven runs at 100% lost the mouse hold in the middle of dragging the thumb, while the PC was being used. Six repeats passed.

Not verified: the window opening at its saved place on the real screen and maximised (off screen only the size can be checked; the rules for the place have unit tests), dragging the thumb with a real mouse, and 200%, which does not fit this screen. Stage 27.1 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.1.exe, SHA-256 3056FAC7B1AB0EF1FFEB5E048BB50AC8DAA49D601D374CDC94665C543288469B
- Instalar_Winhance_Rust_Fase27.1.exe, SHA-256 8C2529C55EED7E179C7D9ED07DFDCA61AFC92DC46B4B9920331D18CC55F2EE66

### Rust stage 27.2 · Clearer repair of a changed plan, focus and real-screen checks · 28 December 2026

- A plan that Windows changed now says "o Windows tem 5% e o valor guardado é 0%", and its button is "Repor no Windows" with a hint that the saved values are written to Windows and do not change. The person had asked which way "Reparar" went. The action itself is unchanged.
- Off-screen checks use a window name of their own, so opening Winhance while a check runs no longer finds the check window.
- Checked with the keyboard: with Tab, every focused control is inside the visible page and shows its frame, on five pages at 100, 125, 150 and 175% and in the light theme (15 of 15 each on the final program). During development one run in 13 missed one frame once and was not repeated.
- Checked on the real screen while the PC was idle: the window opens at the saved place and size, is saved and reopened maximised, restores to the saved place, and a place on a missing screen gives the usual window (6 of 6). The saved entry of the person was put back.
- The Rust linter reports 5 notes of style and no fault. Nothing was changed for them.

166 Rust test runs passed (8, 43 and 115). 942 screens without a control out of place, 27 and 32 window checks at each of four scales, 11 click checks, 86 revisited pages without a difference, 14 isolated installer checks.

Not verified: the hint of the new button under the real pointer (its words were read from the hint window), dragging the scroll thumb with a real mouse, and 200%. Stage 27.2 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.2.exe, SHA-256 78F254FF3B82DDCCCD0C6688E2400B0F466B1960A86BE52E59353E5D998A84E7
- Instalar_Winhance_Rust_Fase27.2.exe, SHA-256 D5A0F8A03000AB35944E3D36C4A6E8D7CB6506A2110B94CDFC2A99A81F214075

### Rust stage 27.3 · The side menu in groups · 28 December 2026

The person chose this from four proposals. The other three (one search for everything, a start page with a summary, lighter cards) were not made.

- The pages on the left are in three named groups: ENERGIA (Planos, Energia, Processador, Ecrãs, Automação), TECLADO (Teclas) and WINDOWS (Privacidade, Sistema, Personalizar, Aplicações). Definições and Mais stay at the bottom, set apart by a line where there is room.
- A window lower than 680 units has no room for the titles and shows a thin line between the groups instead. On this screen (1080 lines at 125%) the usual window has titles. At 150% and 175% the screen itself is too low, so those scales get lines.
- No page moved, the order is the same and so are the keys Ctrl+1 to Ctrl+0.

Checked: one unit test places the menu for every window height from 546 to 1500 units (no entry over another, titles right above their group, no line through an entry). It was seen to fail with a wrong rule. On the final program, at 100, 125, 150 and 175% and in the light theme: something is drawn between two groups and nothing between pages of one group, groups are further apart than pages, and the order is kept (10 of 10 each). 1067 screens without a control out of place. 27 window checks at each of four scales, 15 focus checks at four scales and in the light theme, 11 click checks, 83 revisited pages without a difference, 14 isolated installer checks. 167 Rust test runs passed (8, 43 and 116).

Seen and not explained: of ten runs of the 32 checks of stage 27.1, two had failures (the menu of "Mostrar" did not take its choice once, Ctrl+F did not move the focus once). Six repeats right after passed. A press of the person anywhere closes an open menu of the hidden window, which would explain the first. Not proven.

Not verified: the group titles on the real screen (off-screen pictures only), and the speed, which was not measured again because only the place of twelve entries changed. Stage 27.3 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.3.exe, SHA-256 9950287A75EA75B32A805F012FC2B22320CA6F0374D41990800A2D21E96D94C7
- Instalar_Winhance_Rust_Fase27.3.exe, SHA-256 335AA79D888C1E4CDB286582979B681ACF3171F64A398BC6EABA04722459A303

### Rust stage 27.4 · The plan key answers at once · 28 December 2026

Reported by the person: the message with the plan in use took very long after pressing the key.

- Cause, measured on 27.3 with three presses 3 seconds apart: the plan itself changed in 0.35 to 0.9 seconds, but the message was a Windows notification. Those wait in a queue, and the ones for the second and third press came about 10 seconds after their press.
- The app now draws its own small message (`resident/flyout.rs`), low in the middle of the screen in use. It names the plan with the press, says when Windows confirms it and leaves 2 seconds later. It never takes the focus or the mouse, follows light, dark and high contrast, and is also used for the key that blocks the Windows key. Errors are still Windows notifications.
- During a run of presses the plans are not asked again. Windows held that question, and the message, for up to a second while it changed the plan.
- The screen frequency is adjusted for the last plan of a run only, not for each plan on the way. Six quick presses now end in 1.7 to 2.3 seconds, before 4.3 to 5.6.

Checked on the final program with the real key: 15 presses 0.4 and 3 seconds apart, words changed within 1 to 86 ms; new words on the real screen within 73 to 167 ms (6 presses). Six presses 0.12 seconds apart: some names are skipped while Windows changes the plan, the last one is right. The plan always returned to the first one after full turns. 175 Rust test runs passed (8, 47 and 120); the new test of the named plan was seen to fail with a wrong rule. Click checks 11 of 11, menu 10 of 10, window 27 of 27, isolated installer 14 of 14.

Not verified: the dark message on the real screen (drawn in a test only), high contrast, the message over a full-screen game, the failure message, and the message of the Windows key with the real key. Stage 27.4 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.4.exe, SHA-256 F8D23C666D5BB8B22C2C5A6573CB2136EFC54A61D1FCE0F2320AC2EB4E8B114A
- Instalar_Winhance_Rust_Fase27.4.exe, SHA-256 D2C311C3121F5FC6AD47363FD30409C6CADE1E43E3AE6B3B8F721B5905546AE4

### Rust stage 27.5 · Messages with a symbol, one brightness for every plan · 28 December 2026

Asked by the person: nicer messages, not overdone, with a large symbol for each plan, and the same brightness in the three plans.

- The message is larger and has a colour emoji on a soft tile: ⚡ for performance, ⚖️ for balanced, 🔋 for saving power, 🔒 and 🔓 for the Windows key. The symbol follows the kind Windows gives the plan, not its name, so renamed copies get the right one. The emoji comes from the Windows font (`resident/emoji.rs`, Direct2D in software); no picture is in this repository. Its memory is given back when the message leaves.
- Windows keeps one brightness per plan. Here Equilibrado had 22 and the others 100, so the screen jumped. The app now writes the level of the plan in use to the next one just before the change, for charger and battery apart. A brightness saved for the plan itself in the app wins.

Checked on the final program with the real key: full turns at 45 and at 100 kept the level in every plan; stage 27.3 went from 100 to 22 in the same test. After 30 changes in a row at 45 and at 37 the level was exact. The driver itself reads one point lower for a moment, also in 27.3. 179 Rust test runs passed (8, 49 and 122). Click checks 11 of 11, menu 10 of 10, window 27 of 27, isolated installer 14 of 14.

Found and fixed on the way: after showing a symbol the program ended with error 0xC000000D. It now ends with 0 when closed idle, after a message and during one.

Seen and not explained: in one round three presses in a row never reached the app (no change, no entry in the history). Over 100 later presses did.

Not verified: a plan changed outside the app (Windows settings), which still brings the brightness of that plan; battery power; the dark message on the real screen; high contrast; a full-screen game. A press right while Windows is changing something can take up to about 0.3 seconds to be answered. Stage 27.5 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.5.exe, SHA-256 267611B71DB9B0185B1CF8C11AE233EF1C01B9531B38091CEE44D50E44BB70E3
- Instalar_Winhance_Rust_Fase27.5.exe, SHA-256 428ECE2A5958E30579BEAF37D4F0B84C2C5D13C14E57A972080E068C54211571

### Rust stage 27.6 · The brightness belongs to Windows · 28 December 2026

Decided by the person after 27.5: Windows sets the brightness, so the app no longer copies it from one plan to the next. Windows keeps one level per plan, as before 27.5. The messages with symbols stay, and so do the two key actions that lower and raise the brightness, which nobody asked to remove.

Checked: the only difference left in `resident/power.rs` against 27.4 is the read-only question about the kind of a plan. 177 Rust test runs passed (8, 48 and 121). Click checks 11 of 11, menu 10 of 10, window 27 of 27, isolated installer 14 of 14.

Not verified: the plan key was not pressed again on this build; it was on 27.5, and only the brightness copy was taken out since. Stage 27.6 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.6.exe, SHA-256 487BD89C2D53D88EAD3F7811A23216DD64BEAEA8F4C7CE0D77964D119D0BEAFA
- Instalar_Winhance_Rust_Fase27.6.exe, SHA-256 1DE4875894AFA8FC4B12B9C9B286418CCDDD7A186BF3A5AF48CB0D687C43369B

### Rust stage 27.7 · The plan key no longer blinks the screen on the way · 28 December 2026

Asked by the person: with the plan key the screen went black for a moment, from the icon menu it did not.

- Cause: the key always goes through every plan, and one of them has another screen frequency saved (60 Hz, the others 144). Each change of frequency turns the screen black for a moment. The menu goes straight to the plan.
- After the key, the frequency now waits until the plan has stayed for 3 seconds. Another press starts the wait again. A plan picked in the menu is applied at once, as before, and so are automatic changes.

Checked with the real key, reading each message and pressing again 1.2 seconds later through the three plans: 27.6 changed the frequency twice (144, 60, 144), 27.7 not once. Staying in the saving plan still brings 60 Hz, and leaving it brings 144 back. Between two plans of 144 Hz the menu changes nothing. 179 Rust test runs passed (8, 49 and 122). Click checks 11 of 11, menu 10 of 10, window 27 of 27, isolated installer 14 of 14.

Seen: confirming the saving plan sometimes takes about 5 seconds instead of 1 to 2, in 27.6 as well. Not looked into.

Not verified: whether the eye still sees anything, only the frequency was measured. Stage 27.7 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.7.exe, SHA-256 06EE408AB9E963BAEE164599005137C26FC805351930ECDF4AB826DFE445059A
- Instalar_Winhance_Rust_Fase27.7.exe, SHA-256 72996516BD9BE9F94E3028441AB9A898E7D1DC0FC9339B84816C609CE591D321

### Rust stage 27.8 · One brightness, set in Windows · 28 December 2026

27.6 misread the person. "Windows sets the brightness" meant: the same brightness in every plan, whatever is set in Windows, and nothing about brightness in the app.

- When the brightness changes in Windows, the app gives that level to every plan (charger and battery apart). It also does so when it starts. So the plans agree before any change, also when the plan is changed outside the app. A change of plan by the app copies the level once more just before, for when the icon is not running.
- The key actions "Baixar o brilho" and "Subir o brilho" are gone, and so is the code that talked to the screen. A key that had one goes back to its normal use. The laptop layout leaves F2 and F3 alone.

Checked on the final program: started with 34, 99 and 100 in the three plans, all at 34 after opening; 62, 25 and 80 set in Windows reached every plan; three changes of plan outside the app and three with the real key kept the level; 30 more changes at 47 ended at exactly 47. 181 Rust test runs passed (8, 50 and 123). Click checks 11 of 11, menu 10 of 10, isolated installer 14 of 14, window 27 of 27 in three of four runs (one run found one list border cut; not explained, not seen again).

Not verified: battery power, and an external screen, whose own brightness Windows does not control. While the icon is closed, a plan changed outside the app keeps its own level. Stage 27.8 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.8.exe, SHA-256 82AB85BBA2C0C09423320D8ADA2C090D7A517755F037C5CDB500DA1C09392786
- Instalar_Winhance_Rust_Fase27.8.exe, SHA-256 C4BFDB4BB5AA44A8981E0C6F13F4C32C0323DD2F0CFB50D2034F55AD328389A4

### Rust stage 27.9 · Faster answer, screen names, "Ir para", shorter history · 29 December 2026

Four improvements that the person chose from five proposals.

- **The plan message confirms sooner.** 27.8 said "ativo" only after all 74 values were checked. It now says so when Windows reports the plan, and the check goes on behind it. A failed check replaces the message. With the real key, 15 changes each: 2.7 seconds on average before, 0.4 after. In 24 confirmations the plan named was the active one every time.
- **Not done, because the measurement was against it:** saving 5% instead of 0% for the minimum processor state, and writing the values before the change. Neither made it faster (12 changes each). Windows itself takes 0.6 to 4 seconds for the same change.
- **Screens have their real names:** "Ecrã do portátil" and the name the screen reports, instead of "Generic PnP Monitor · 5". Equal names get a number. Without an answer from Windows the old name stays.
- **"Ir para…"** beside the search lists the groups of a page and goes to the chosen one (also Ctrl+G). It is there from four groups on, and is an icon in narrow windows.
- **The history** has one line for each plan and day for corrected processor values, with the count, instead of up to six lines each time. Plan names replace the long codes. Lines written before stay as they were.

Checked: 184 Rust test runs passed (9, 51 and 124). 285 screens at three scales without a control out of place. The new list 12 of 12 at 100, 125 and 150%, click checks 11 of 11, menu 10 of 10, window 27 of 27, keys and filters 32 of 32, focus 15 of 15, isolated installer 14 of 14. Brightness, screen frequency and closing were tested again with the real key.

Not verified: the message of a failed check, two equal screens (test only), the light theme of the new list. Stage 27.9 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.9.exe, SHA-256 220A1E56AB4216524CFE9C8FABF3ABCB1AEF9E8D6C01CC13F9289F3D86EB7143
- Instalar_Winhance_Rust_Fase27.9.exe, SHA-256 719FBDDB3823D6388AF91683163E4622321A164E73DFFAF6DB61BC60099CD544

### Rust stage 27.10 · Seven improvements from a wider search · 29 December 2026

Four reviewers looked for improvements and four others tried to refute them. The person chose these seven from the result.

- **Search** ignores accents: "ecra", "suspensao" and "servico" find what they mean, on all three kinds of pages.
- **Three AI texts** said the opposite of their switch. They now say what it does when it is on.
- **Advice:** the minimum processor state is advised at 0%, not 100% on the charger. UAC, Smart App Control and the lock screen carry no advice, and their less safe choice asks first. These decisions are in `extras/polish_rust_texts.py` and survive a new export.
- **Copies of the preferences:** besides the single backup, which every change of plan replaces, the folder Copias keeps how they were before the first change of a day, for the last seven days with changes. Another chosen plan alone makes no copy. "Recuperar uma cópia local" lists them and marks those that equal the present state.
- **Plans** keep the order of the plan key, whatever is active, with the symbols of the message, and different frequencies name their screen.
- **The open window** follows the battery, reads again when the person comes back after ten seconds, drops "X está ativo" when the plan changed elsewhere, and no longer reads everything for each function key.
- **Several presses of the plan key:** a plan that is only passed is activated but not checked. Its values are written all or not at all, and it is not remembered. A full turn back to it finishes it.

Found while testing and fixed: when Windows insisted on 5% for a saved 0%, the app took the whole change of plan back (also on 27 December, with an older version). With the key or the icon menu the chosen plan now stays, and the check that follows six seconds later puts the 0% back or says that it could not.

Measured in turns with 27.9, four rounds, from the last press to "ativo": two presses 4.7 to 3.0 seconds, three 1.6 to 1.0, four 0.7 to 0.2. Windows itself varies a lot. In the last series all 74 values and the remembered plan were right after each of 15 bursts, 45 fast presses all counted, and "ativo" named the active plan 17 of 17 times. Brightness, frequency and closing were tested again with the real key.

197 Rust test runs passed (9, 55 and 133). Window checks: 11, 10, 27, 32, 15, 12 and 6, isolated installer 14 of 14. The click checks failed in 2 of 12 runs over the last builds. 27.9 failed in the same way in 1 of 5 runs in turns: the menu of a hidden window closes when the PC is in use.

The live tests ran before the last small change, which only touches the list of copies in the window.

Not verified: a second review by others (it could not be run), the insisting Windows after the fix (unit test only), choosing a copy in the real window (the list and the merge are tested, the click is not), high contrast. Stage 27.10 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.10.exe, SHA-256 6E3A1960AC3F2310DC48FB3521126940B734F61F94975B4716795F5801D591BB
- Instalar_Winhance_Rust_Fase27.10.exe, SHA-256 7E6F13D8986B2026F85AD687F342912C9F25DE8D7A3210C20B2F2D40558186C5

### Rust stage 27.11 · The power mode of Windows, a window that does not wait, undo · 29 December 2026

The person chose these six points.

- **The power mode of Windows lies over the Balanced plan.** With "Melhor desempenho" on the charger, Windows used 100% for the minimum processor state and 0% for the energy preference, while the plan held 0% and 45%. The earlier checks only looked at what the plan holds. The page Planos now shows the mode and lets the person change it. It names the values that Windows replaces, but only those that Windows itself reports as in use and that are the values of the mode. "Usar os valores do plano" sets the mode to Equilibrado for the present source. Windows then writes its own 5% in the plan, and the app puts the saved values back. Checked live: 0% and 45% in use afterwards. In the other two plans the mode replaced nothing.
- **Ativar no longer holds the window.** The change and the reading after it run on another thread. Longest wait for an answer, screen at the same rate: 0.6 to 0.7 seconds with 27.10, at most 0.016 now. While the screen changes between 60 and 144 Hz all of Windows stands still for about 1.7 seconds, its taskbar too. Another plan chosen meanwhile follows, a typed value is saved afterwards, and closing the window waits for the change.
- **Anular** in the message puts back every option that a click changed, also the 17 of the visual effects and the 16 of the advertising group. It is not offered when an earlier state is not known. A state with less protection asks first.
- **The menu of the icon** takes a plan while another change runs. The plan of the menu is the last word, and later presses of the key count from there.
- **Texts:** "Mostrar pasta pessoal" is the page Base. The three scheduled tasks say what Windows says about them. 17 choices that did not fit in their lists are shorter, and a test keeps it so.
- **Energia** has six groups instead of thirteen, with the buttons and the Start menu together.

Found while testing and fixed: the window still took a whole change of plan back when Windows insisted on 5% (27.10 had only corrected the key and the menu). A click that the end of a change interrupted was lost when the page moved under it (0 of 3 before, 3 of 3 now).

Checked: 204 Rust test runs passed (9, 55 and 140), isolated installer 14 of 14, the pages Planos and Energia at 100, 125, 150 and 175% without a control out of place. Live, with the consent of the person: menu during a change 7 of 7 in each of four runs, all 74 values right after each change, "ativo" right 16 of 16 times, exit code 0 in three situations. A second plan chosen with a click of normal length was reached 10 of 10 times. In 2 more the press fell into the standstill of a change of rate, where Windows itself cancels it. Mode, plan and preferences were put back as they were.

Not verified: battery power, Anular with real options (the test uses its own part of the registry), a change of an administrator option and its way back, high contrast, a real mouse. Stage 27.11 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.11.exe, SHA-256 9FBB6B0BD12C5599EF523BFA2C2D8BA4F2280F519F549A6D60E09470CB2DAF45
- Instalar_Winhance_Rust_Fase27.11.exe, SHA-256 9ECCE278C862FA9FBEA4FF93C61CC86ECCE169FA08DC8F8821ADBB2C2B139C9A

### Rust stage 27.12 · Reading without waiting, a history that survives, the energy saver of Windows · 31 December 2026

The person chose these five points.

- **The window reads on another thread** when something changes elsewhere, when the person comes back to it and after an option changes. Longest wait for an answer in turns with 27.11: 69 to 94 milliseconds before, 1 to 3 after. With an open window and the plan key on a busy PC: 0.56 seconds before the last correction, at most 0.03 after. A reading that is older than a change made meanwhile is thrown away and done again.
- **The histories survive a power loss.** On 30 December the PC stopped without shutting down and 93 empty bytes took the place of the last line. Each line now goes to the disk at once, a rewritten file replaces the old one only when it is complete, and empty bytes are removed at the first line of each start. With the real file: 93 before, none after, and none of the 1357 other lines lost.
- **The menu of the icon** shows the same message as the plan key. When Windows uses other processor values than those of the plan, the menu says so and offers "Usar os valores do plano".
- **A plan that saves energy** gets no advice for speed. Of nine stars on the page Processador for Poupança none is left.
- **Three corrections:** the suggested keys leave the key alone that changes the plan, the thumbnails are one option instead of two opposite ones, and the file carries its number in both forms (27.11 still said 2710).

Found while testing and fixed: with **the energy saver of Windows** on, it decides the mode, whatever is chosen, on battery and with the charger. 27.11 offered a button there that said it was done and changed nothing. The page and the menu now name the energy saver and make no offer that cannot be kept. The first version of the menu asked Windows before opening and took 0.2 to 0.5 seconds. The answer is now kept ready and the menu opens in 0.02 to 0.03 while the PC is at rest, as in 27.11.

Checked: 213 Rust test runs passed (12, 57 and 144), isolated installer 14 of 14. Live, with the consent of the person: the menu told the truth about the three plans, messages and an open window 9 of 9, menu during a change 7 of 7, "ativo" right 12 of 12 times, exit code 0 in three situations. "Ativar" in turns with 27.11: 12 of 12 each, the same times. Windows itself writes its processor values again several times in the first seconds of Poupança. The app put them back each time, once only after 13 seconds. 27.11 does the same. Plan, mode and preferences were put back as they were.

Not verified: the offer in the menu with the energy saver off (the same change was tested in the window in 27.11), a real power loss, high contrast. Stage 27.12 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.12.exe, SHA-256 B026BEAA71342B6C972FFDEA5A326FEE7EF9946D99430BE1086ACC70EEA09AD6
- Instalar_Winhance_Rust_Fase27.12.exe, SHA-256 7D513FA4ED38F63D6963BDD0ADC8D9584C5AA1F54CBA524BD6401B6CF2CC5BDB

### Rust stage 27.13 · Opens faster, one search for everything, plans confirmed at once · 31 December 2026

The person chose these five points. The first one corrects a delay that 27.12 brought.

- **The window opens faster again.** 27.12 asked Windows which power mode counts before it showed the window, and that takes a fifth of a second. The question now follows afterwards. In turns, 27.11 / 27.12 / 27.13: 107 / 308 / 115 milliseconds.
- **One search for the whole app**, on every page. The results of the open page come first, the others say where they live, such as "Energia · Suspender e hibernar · Equilibrado", and apps have a link. It looks for the beginnings of words, all of them, in any order: "tema" no longer finds every "sistema", and "drive" finds OneDrive. Only when no word begins like that do parts of words count.
- **"Ativar" says at once that the plan is active** and that the check goes on. On the page 0.5 to 1.3 seconds after the click, 1.8 to 7.4 before. Leaving Poupança takes up to 7 seconds, because Windows is that slow then. A failed check still replaces the message.
- **The energy saver of Windows** in each plan, in the group Bateria of the page Energia: the battery level that turns it on, and its policy. Windows keeps both in the plan. They are not part of the saved profiles, because earlier versions refuse a whole profile with a setting they do not know. Microsoft does not say what the policy "Agressivo" changes, and the card says that.
- **Settings without effect** on a processor that chooses its speed by itself (HWP) are behind one card with "Mostrar". Four of twelve on this PC.

Found while testing and fixed: Windows takes the preferences file away for a moment while it is replaced, and a reader then used the copy, one change older. In a test 1868 of 47730 readings before, none after. Nothing was lost by it.

Checked: 217 Rust test runs passed (13, 57 and 147), isolated installer 14 of 14, all window checks, 184 screens without a control out of place. Live, with the consent of the person: the level of the energy saver changed and put back in a resting plan and in the active one, 4 of 4, menu during a change 7 of 7, exit code 0 in three situations. Plan, values and preferences were put back, and the icon was left closed, as it was found.

Not explained: once in 53 clicks on "Ativar" with the final file nothing followed. 48 more under the same conditions did not show it again. The keyboard checks failed twice in ten runs while the PC was in use, and not in the runs after that.

Not verified: the effect of the level and the policy on battery, a processor without HWP (test only), high contrast. Stage 27.13 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.13.exe, SHA-256 638B487E40F9FFFBC5EEE871A5D6A21F37490C2AB17A0C9B6E08A8ADDDB6662F
- Instalar_Winhance_Rust_Fase27.13.exe, SHA-256 9E44DF2D0CA2A86727EC845BC5B6417627E5D12D68388D509CC16783888E4E9E

### Rust stage 27.14 · The window and the icon take turns, newer versions are found · 1 January 2027

The person chose these three points. The first two correct faults of earlier stages.

- **The window and the icon take turns.** Only one of them can change the plans at a time, and each gave up after half a second. Changes can take Windows several seconds, so choices were lost. They now wait up to 20 seconds, on threads of their own. If that is still not enough, the icon puts its check off and does not pause the protection of the saved values. That pause was in the history twice on 31 December.
- **Saving a value no longer holds the window.** Longest wait for an answer while a value is saved: 0.42 seconds with 27.13, 0.008 now.
- **"Procurar novas versões"** opened the page of releases on GitHub, which is empty. It now reads the list of the folder instaladores, compares the numbers and offers the page of a newer installer. It asks GitHub only when the person chooses it, and sends nothing about the PC.
- **Failures of the window** in changing plans and values are written in the history of energy, where the icon writes its own.

Checked: 220 Rust test runs passed (13, 58 and 149) and one more with the real answer of GitHub, isolated installer 14 of 14, all window checks. Live, with the consent of the person, while a test kept the plans busy for three seconds: with 27.13 "Ativar" and a typed value were lost, each time, two rounds for "Ativar". With 27.14 both were done, 10 of 10 checks in two rounds. "Ativar" from rest, 15 changes with each version in turns: 0.5 seconds in the middle with both. Menu during a change 7 of 7, exit code 0 in three situations.

An error of the tests, not of the app: one script pressed Enter in the wrong place and changed three values of the plan Poupança. They were put back at once from a copy made before, and compared value by value. The script now makes sure where the cursor is.

Not verified: the postponed check of the icon live (a live test did not meet the moment, also not with 27.13, so only the waiting itself is tested), a newer version that really exists, no Internet, high contrast. Stage 27.14 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.14.exe, SHA-256 28BC83285AF68ED192EFD1163B7BD682D922210E5AF6343BAF9EA9BFB5AD7979
- Instalar_Winhance_Rust_Fase27.14.exe, SHA-256 60674C8DEE977E03F927340B38866D083C7B145F07D97E4F6C100F638FEE68DA

### Rust stage 27.15 · Installed apps told right, tasks that are gone, a faster list · 1 January 2027

The person chose these three points. They come from a comparison of what the app says with what Windows says: 226 apps and 342 options on this PC.

- **Three apps were shown as installed that were not:** PDFgear, Revo Uninstaller and Python 3.13. Names of programs can have gaps in braces, such as "Opera {version}", and the identifiers of two installers have braces of their own. They were read as gaps, so any program with the same kind of installer fitted, 19 on this PC. The name for Python 3.13 fitted every Python. An identifier now only fits itself, and a test makes sure that no pattern fits a program nobody knows.
- **Scheduled tasks that are gone** are no longer listed. An update of Windows can leave their entry behind without the task, and the app showed "Desconhecido" and asked for administrator rights. The compatibility appraiser has another name in newer versions, and the option now covers both. On this PC it reads "Ligado", as Windows says.
- **The list of apps** keeps the last answer of winget and shows it until the new one is there. All 186 buttons of "Outras" after 1.1 seconds instead of 4.5, with the same result in the end. On battery the wait was 9 seconds. Only names of packages are kept, and no button depends on them for what it does.

Checked: 224 Rust test runs passed (13, 58 and 153), isolated installer 14 of 14. The comparison again: four apps differ from the list of winget, and the registry shows that all four are installed. 39 apps have nothing to compare with.

Not verified: turning the renamed task off and on (it needs administrator rights), removing an app, the kept list written by the real window (its parts are tested, and the speed with a list made for the test). Stage 27.15 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.15.exe, SHA-256 19596D32A40EDD684ABB421F36DF01C3980A693DEE46A994EDC43747478B4DA6
- Instalar_Winhance_Rust_Fase27.15.exe, SHA-256 9D0A837CA340DE18995F5BEE5FBF6432ADDDEC3084D1B3F2196DD41F0FFC91D8

### Rust stage 27.16 · The power mode of Windows follows the plan · 2 January 2027

The person asked why Windows says "Melhor desempenho" when another plan is chosen, and wanted that simpler and automatic.

- **The plan is the only choice.** Poupança sets the mode "Melhor eficiência energética", Equilibrado the balanced mode, which lets the values of the plan count, and Elevado "Melhor desempenho". That happens with every way to change the plan, after a change between charger and battery, and also when the mode is changed in Windows itself. Should another program insist, the app stops after five changes in half a minute and tries again later.
- **The page Planos is simpler.** The card with the mode, its list and the percentages is gone. A switch "Modo de energia do Windows igual ao plano" is on by default. Who turns it off gets the old card back.
- **The energy saver of Windows** is another switch of Windows, and programs have no documented way to turn it off. When it limits the active plan, the plan says so in one sentence, with the button "Desligar no Windows". The menu of the icon has the same.

Checked: 227 Rust test runs passed (15, 58 and 154), isolated installer 14 of 14. Live, with the consent of the person: each mode in each plan leaves the plan and its saved values alone. The mode followed six changes of plan with the key and the menu, and came back within 0.7 seconds after a change in Windows, 11 of 11. In the real window "Ativar" and the new switch 6 of 6. The plan key from rest in turns with 27.15, 12 changes each: the same times. Exit code 0 in three situations. Plan, values, preferences and mode were put back as they were.

Not verified: pulling the charger out and in with this version, the balanced plan with the energy saver off (the values counted then in the test of 27.11), the entry of the menu that opens the settings. One live script stopped because it read the preferences while they were being saved. Stage 27.16 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.16.exe, SHA-256 79CA5719ADD14EA3AA3C894AB621DC286240862659EBB13C63A36009A8218DD5
- Instalar_Winhance_Rust_Fase27.16.exe, SHA-256 72E829B364CA0AFA6C8631DECB46134A2E3CC01F8A172184EB971E1D2F77BD7B

### Rust stage 27.17 · The defaults of the power settings come from Windows · 2 January 2027

The app had one list of defaults for every plan. Windows has others for each kind of plan, and the maker of the PC can change them. So the arrow "usar o valor predefinido" wrote values that are not those of Windows, and the label "Predefinição" was missing on many settings that still had theirs.

- **Each plan shows its own defaults**, as Windows gives them with its own function (PowerReadACDefaultIndex and PowerReadDCDefaultIndex). A plan with another name has those of its kind. Where Windows gives no answer, no arrow is offered.
- Saved values do not change by this. Only the label and what the arrow would write are different.

Checked: every default that the window shows for the three plans of the person, against the answer of Windows: 59 of 114 right with 27.16, 114 of 114 now. 229 Rust test runs passed (15, 58 and 156), isolated installer 14 of 14. The window opens about as fast as before (0.31 and 0.33 seconds in the middle of nine, the ranges overlap).

Not verified: pressing the arrow with the real window. It uses the same way to save as before. Stage 27.17 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.17.exe, SHA-256 C45498393554328F44FBAC756D2D5863CF11AAFB78F85DD5F6BED4ED935383D9
- Instalar_Winhance_Rust_Fase27.17.exe, SHA-256 9F48E54361BAF92BF1AF329C146A8620A5FC8F63F5E016F22EE893C3F66D9C22

### Rust stage 27.18 · Options that write the rules Windows reads · 2 January 2027

The rules that the app writes were compared with the policy definitions that come with Windows. Some had no effect.

- **"Notificações de atualização" works.** It wrote a value that Windows does not know and never set the level, and its "off" was the usual behaviour of Windows. Off now hides the notices of Windows Update except those about a restart (SetUpdateNotificationLevel and UpdateNotificationLevel, both 1). On removes the rule.
- **The five options of Paint use the key that Windows reads**, Microsoft\Windows\CurrentVersion\Policies\Paint.
- **"Conectores de agente de IA" uses the official rule**, ConfigureAgentConnectors.
- **Four options are only shown when this Windows knows their rule**: the agent workspaces, the remote agent connectors, the access to generative AI and the second option about Recall snapshots. Windows lists the rules that it obeys below PolicyManager\default. The option with the official rule for the snapshots (DisableAIDataAnalysis) now has the name that says so.
- **Options of Edge, Paint and OneDrive are only shown while the program is installed.** After installing one, they are there the next time the window opens.

Checked: 238 Rust test runs passed (16, 61 and 161). The new test of the rules fails with the old list. States read from this Windows before and after: 22 options left out and two states corrected, nothing else. The tab "Inteligência artificial" went from 42 to 21 options, and with Edge and OneDrive pretended their options came back. Isolated installer 14 of 14, window checks 127 of 128 in the full run, and the one that failed (see below) passed in 3 of 3 repeats alone. The window opens as fast as before (0.34 and 0.33 seconds in the middle).

One click check failed now and then, with 27.17 too. Simulated changes are not written, so a message of the running icon that makes the window read Windows again takes them back (9 of 9 when provoked). 321 clicks in a row lost none.

Not verified: the corrected rules on the real Windows, because they change settings of the person. Paint and Edge are not installed on this PC. Two rules of Paint (DisableGenerativeErase and DisableRemoveBackground) are not in the definitions of Windows. The rules of Office do not come with Windows and were not compared. Stage 27.18 was not installed.

Copies in Downloads
- Winhance_Rust_Fase27.18.exe, SHA-256 CE88AC3A488DBB4DD2F446FFBFB9803AADE070527E9B7732B953F301B3573FE2
- Instalar_Winhance_Rust_Fase27.18.exe, SHA-256 B5B3449A632A7978452C60E3DC1C08832F6B90DC85B044CFC631BFCD09754793
