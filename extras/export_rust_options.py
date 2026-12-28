"""Build the native window's Privacy, System and Customize options from the original definitions.

1. dotnet run --project extras/DefinitionDump -- <Winhance.Core.dll> <definitions.json>
2. python -X utf8 extras/export_rust_options.py <definitions.json>
3. python -X utf8 extras/polish_rust_texts.py
Every state becomes a list of registry steps, so the native side runs no scripts.
"""
import base64
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXT = json.loads(
    (ROOT / "src/Winhance.UI/Features/Common/Localization/pt.json").read_text("utf-8-sig")
)
OUT = ROOT / "src/Winhance.Rust.Power/src/shell"
AREAS = [
    ("PrivacyAndSecurityOptimizations", "privacy"),
    ("GamingAndPerformanceOptimizations", "games"),
    ("UpdateOptimizations", "updates"),
    ("SoundOptimizations", "sound"),
    ("NotificationOptimizations", "notices"),
    ("ExplorerCustomizations", "explorer"),
    ("TaskbarCustomizations", "taskbar"),
    ("StartMenuCustomizations", "start"),
    ("WindowsThemeCustomizations", "theme"),
]
# These clear layouts for good and cannot be undone, so they stay in the original.
SKIP = {"start-menu-clean-10", "start-menu-clean-11", "taskbar-clean"}
# These run scripts: network adapters, a renamed system file and restore points.
SKIP |= {"gaming-dns-server", "gaming-touch-keyboard-service", "system-restore-protection"}
UPDATES = "updates-policy-mode"
# Groups of the long performance page that have a tab of their own.
TABS = {"System Services": "services", "Scheduled Tasks": "tasks", "Visual Effects": "effects"}
# Turning these off makes Windows easier to attack.
PROTECTION = {"gaming-virtualization-based-security", "gaming-memory-integrity"}
# Names that the Portuguese texts of the original leave in English.
NAMES = {
    "gaming-disable-mpo": "Sobreposição de múltiplos planos (MPO)",
    "gaming-ai-fabric-service": "Serviço de IA do Windows (AI Fabric)",
    "gaming-task-windows-ai": "Tarefas de IA do Windows",
    "gaming-task-office-actions-server": "Tarefa de IA do Office (Actions Server)",
}
MASTER = "privacy-ads-promotional-master"
HIVES = {
    "HKEY_CURRENT_USER": "HKCU",
    "HKEY_LOCAL_MACHINE": "HKLM",
    "HKEY_CLASSES_ROOT": "HKCR",
}


def short(path):
    hive, rest = path.split("\\", 1)
    # ControlSet001 is not always the control set in use.
    return HIVES[hive] + "\\" + rest.replace("ControlSet001", "CurrentControlSet")


def first(values):
    return next((v for v in values or [] if v is not None), None)


def step(reg, on, value=None, given=False):
    row = plain_step(reg, on, value, given)
    if reg.get("ApplyPerNetworkInterface") or reg.get("ApplyPerMonitor"):
        row["do"] = {"set": "each", "delete": "drop"}[row["do"]]
    if "CompositeStringKey" in reg:
        row.update({"do": "part", "p": reg["CompositeStringKey"]})
    return row


def plain_step(reg, on, value, given):
    key, name = short(reg["KeyPath"]), reg.get("ValueName")
    if name is None:
        return {"do": "make" if on else "remove", "k": key}
    index = reg.get("BinaryByteIndex")
    if "BitMask" in reg:
        bit = bool(value) if given else on
        return {"do": "bit", "k": key, "n": name, "i": index, "m": reg["BitMask"], "v": int(bit)}
    if not given:
        value = first(reg.get("EnabledValue" if on else "DisabledValue"))
    if reg.get("ModifyByteOnly"):
        return {"do": "byte", "k": key, "n": name, "i": index, "v": value or 0}
    if value is None:
        return {"do": "delete", "k": key, "n": name}
    if reg["ValueType"] == "String":
        value = str(value)
    return {"do": "set", "k": key, "n": name, "v": value}


def unescape(text):
    return re.sub(r"\\(.)", r"\1", text)


def import_steps(content):
    """The same result as reg import, as plain steps."""
    steps, key = [], None
    for line in re.sub(r"\\\r?\n\s*", "", content).splitlines():
        line = line.strip()
        if not line or line.startswith((";", "Windows Registry")):
            continue
        if line.startswith("["):
            remove = line.startswith("[-")
            key = short(line.strip("[]").lstrip("-"))
            steps.append({"do": "remove" if remove else "make", "k": key})
            continue
        name, value = re.match(r'(@|"(?:[^"\\]|\\.)*")=(.*)$', line).groups()
        name = "" if name == "@" else unescape(name[1:-1])
        row = {"do": "set", "k": key, "n": name}
        if value == "-":
            row["do"] = "delete"
        elif value.startswith('"'):
            row["v"] = unescape(value[1:-1])
        elif value.startswith("dword:"):
            row["v"] = int(value[6:], 16)
        else:
            kind, data = re.match(r"hex(?:\((\w+)\))?:(.*)$", value).groups()
            row["v"] = {"hex": data.replace(",", "").strip()}
            row["t"] = int(kind or "3", 16)
        steps.append(row)
    return steps


def group(name):
    if name is None:
        return TEXT["SettingGroup_General"]
    plain = re.sub(r"[^A-Za-z0-9]+", "_", name).strip("_")
    for key in (plain, plain.replace("_", ""), name.replace(" ", "_")):
        if f"SettingGroup_{key}" in TEXT:
            return TEXT[f"SettingGroup_{key}"]
    raise KeyError(name)


def states(s):
    regs = s.get("RegistrySettings", [])
    result = []
    if s.get("InputType", "Toggle") == "Toggle":
        for on in (False, True):
            if s.get("RegContents"):
                part = "EnabledContent" if on else "DisabledContent"
                steps = [x for c in s["RegContents"] for x in import_steps(c.get(part) or "")]
            else:
                steps = [step(r, on) for r in regs]
                for task in s.get("ScheduledTaskSettings", []):
                    steps.append({"do": "task", "k": task["TaskPath"], "v": int(on)})
            if s["Id"] == "explorer-customization-legacy-notepad" and on:
                app = r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\notepad.exe"
                steps.append({"do": "remove", "k": app})
            result.append({"steps": steps})
        return result
    label = s.get("LocalizationId", s["Id"])
    for index, option in enumerate(s["ComboBox"]["Options"]):
        name = option["DisplayName"]
        text = TEXT.get(name) or TEXT.get(f"Setting_{label}_Option_{index}") or TEXT[f"ServiceOption_{name}"]
        wanted = option.get("ValueMappings")
        steps = []
        if s["Id"] == "taskbar-system-tray-icons-11":
            if option["Script"] != "None":
                show = int(option["Script"] == "Enabled")
                notify = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\TrayNotify"
                steps = [
                    {"do": "set", "k": notify, "n": "SystemTrayChevronVisibility", "v": 1 - show},
                    {"do": "each", "k": r"HKCU\Control Panel\NotifyIconSettings", "n": "IsPromoted", "v": show},
                ]
        elif s["Id"] == UPDATES and index == 3:
            pass  # The original refuses this one, because it changed protected files.
        elif s["Id"] != MASTER or index != 2:
            for r in regs:
                key = r.get("ValueName", "KeyExists")
                if key not in wanted:
                    raise KeyError((s["Id"], key))
                value = wanted[key]
                if value is None:
                    steps.append(step(r, False))
                else:
                    steps.append(step(r, True, value, True))
            if option.get("Script") == "Enabled":
                steps.insert(0, {"do": "icon", "k": ""})
        if s["Id"] == UPDATES and steps:
            # Undoes services that an earlier version turned off.
            steps += [{"do": "wake", "k": "wuauserv", "v": 3}, {"do": "wake", "k": "UsoSvc", "v": 2}]
        row = {"name": text, "steps": steps}
        if option.get("Warning"):
            row["warn"] = TEXT[f"Setting_{label}_OptionWarning_{index}"]
        if wanted is not None:
            row["match"] = wanted
        result.append(row)
    return result


def describe(detail, toggle, recommended):
    """On means allowed, but the original describes what turning it off does."""
    if toggle and recommended == 0:
        return re.sub(r"^(Desativa|Bloqueia|Impede) ", "Permite ", detail)
    return detail


def unsigned(value):
    """The registry keeps -1 as 4294967295."""
    if isinstance(value, dict):
        return {k: unsigned(v) for k, v in value.items()}
    if isinstance(value, list):
        return [unsigned(v) for v in value]
    if type(value) is int and value < 0:
        return value & 0xFFFFFFFF
    return value


def toggle_level(s, field, explicit):
    """The toggle position that a recommended or default value stands for."""
    if explicit in s:
        return int(s[explicit])
    for r in s.get("RegistrySettings", []):
        value = r.get(field)
        if value is None:
            continue
        if value in (r.get("EnabledValue") or []):
            return 1
        if value in (r.get("DisabledValue") or []):
            return 0
    return None


def main():
    data = json.loads(Path(sys.argv[1]).read_text("utf-8"))
    settings = {}
    for name, page in AREAS:
        for key, value in data.items():
            if key.startswith(name + "."):
                for s in value["Settings"]:
                    settings[s["Id"]] = (TABS.get(s.get("GroupName"), page), s)
    presets = settings[MASTER][1]["SettingPresets"]
    result = []
    for identity, (page, s) in settings.items():
        if identity in SKIP:
            continue
        # The promotional master option controls these, so they stay next to it.
        notification = page == "notices" and identity in presets["0"]
        if notification:
            page = "privacy"
        label = s.get("LocalizationId", identity)
        toggle = s.get("InputType", "Toggle") == "Toggle"
        needs, before = [], []
        for d in s.get("Dependencies", []):
            kind = d.get("DependencyType", "RequiresEnabled")
            if kind == "RequiresValueBeforeAnyChange":
                # The master option reads its parts instead.
                if d["RequiredSettingId"] != MASTER:
                    options = settings[d["RequiredSettingId"]][1]["ComboBox"]["Options"]
                    names = [o["DisplayName"] for o in options]
                    before.append([d["RequiredSettingId"], names.index(d["RequiredValue"])])
                continue
            wanted = 1
            if kind == "RequiresSpecificValue":
                options = settings[d["RequiredSettingId"]][1]["ComboBox"]["Options"]
                wanted = [o["DisplayName"] for o in options].index(d["RequiredValue"])
            elif kind != "RequiresEnabled":
                raise KeyError(kind)
            needs.append([d["RequiredSettingId"], wanted])
        reads = []
        for r in s.get("RegistrySettings", []):
            row = {"k": short(r["KeyPath"])}
            for ours, theirs in (("n", "ValueName"), ("on", "EnabledValue"), ("off", "DisabledValue"), ("default", "DefaultValue"), ("i", "BinaryByteIndex"), ("m", "BitMask"), ("p", "CompositeStringKey")):
                if r.get(theirs) is not None:
                    row[ours] = r[theirs]
            if r.get("ApplyPerNetworkInterface") or r.get("ApplyPerMonitor"):
                row["each"] = True
            reads.append(row)
        reads += [{"task": t["TaskPath"]} for t in s.get("ScheduledTaskSettings", [])]
        options = [] if toggle else s["ComboBox"]["Options"]
        pick = lambda f: next((i for i, o in enumerate(options) if o.get(f)), None)
        row = {
            "id": identity,
            "page": page,
            "group": group(settings[MASTER][1]["GroupName"] if notification else s.get("GroupName")),
            "title": NAMES.get(identity) or TEXT[f"Setting_{label}_Name"],
            "detail": TEXT[f"Setting_{label}_Description"],
            "toggle": toggle,
            "choice": bool(s.get("IsSubjectivePreference")),
            "recommended": toggle_level(s, "RecommendedValue", "RecommendedToggleState") if toggle else pick("IsRecommended"),
            "default": toggle_level(s, "DefaultValue", "DefaultToggleState") if toggle else pick("IsDefault"),
            "states": states(s),
            "reads": reads,
        }
        if identity not in PROTECTION:
            row["detail"] = describe(row["detail"], toggle, row["recommended"])
        if s.get("ScheduledTaskSettings"):
            row["default"] = int(all(t["DefaultState"] for t in s["ScheduledTaskSettings"]))
        if needs:
            row["needs"] = needs
        if before:
            row["before"] = before
        if s.get("AutoEnableSettingIds"):
            row["also"] = [[i, 1] for i in s["AutoEnableSettingIds"]]
        if s.get("ResolveUnmatchedToDefault"):
            row["loose"] = True
        if s.get("RestartProcess"):
            row["restart"] = s["RestartProcess"].lower()
        if identity in PROTECTION:
            row["states"][0]["warn"] = f"AVISO: {row['detail']}."
        # The original restarts a service for the first one. Signing in again does the same.
        if s.get("RequiresRestart") or s.get("RestartService"):
            row["reboot"] = True
        limits = [22000 if s.get("IsWindows11Only") else 0, 21999 if s.get("IsWindows10Only") else 99999]
        builds = s.get("SupportedBuildRanges") or [[s.get("MinimumBuildNumber") or limits[0], s.get("MaximumBuildNumber") or limits[1]]]
        if builds != [[0, 99999]]:
            row["builds"] = [[max(a, limits[0]), min(b, limits[1])] for a, b in builds]
        if s.get("MinimumBuildRevision"):
            row["revision"] = s["MinimumBuildRevision"]
        if s.get("MaximumBuildRevision"):
            raise KeyError("MaximumBuildRevision")
        if identity == MASTER:
            row["presets"] = [[[k, int(v)] for k, v in presets[str(i)].items()] for i in (0, 1)]
        elif s.get("SettingPresets"):
            row["presets"] = [[[k, int(v)] for k, v in s["SettingPresets"][str(i)].items()] for i in range(len(s["SettingPresets"]))]
        result.append(row)
    lines = ",\n".join("  " + json.dumps(unsigned(row), ensure_ascii=False) for row in result)
    (OUT / "tweaks.json").write_text(f"[\n{lines}\n]\n", "utf-8", newline="\n")
    script = settings["explorer-customization-shortcut-arrow"][1]["PowerShellScripts"][0]["EnabledScript"]
    (OUT / "blank.ico").write_bytes(base64.b64decode(re.search(r"\$b64='([^']+)'", script).group(1)))
    print(len(result), "options written")


if __name__ == "__main__":
    main()
