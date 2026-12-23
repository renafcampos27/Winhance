"""Build the native window's power catalog from the original Winhance definitions.

Run from any folder with: python -X utf8 extras/export_rust_power_catalog.py
It reads the C# setting list and the Portuguese texts, so the native window keeps
the same names, descriptions, groups, options and recommended values.
"""
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODELS = ROOT / "src/Winhance.Core/Features/Optimize/Models"
TEXT = json.loads(
    (ROOT / "src/Winhance.UI/Features/Common/Localization/pt.json").read_text("utf-8-sig")
)
TARGET = ROOT / "src/Winhance.Rust.Power/src/shell/catalog.json"


def templates():
    source = (MODELS / "PowerTemplates.cs").read_text("utf-8-sig")
    found = {}
    for block in re.split(r"public static readonly ComboBoxMetadata ", source)[1:]:
        name = re.match(r"\w+", block).group(0)
        found[name] = [
            [int(value), TEXT[key]]
            for key, value in re.findall(
                r'DisplayName = "([^"]+)".*?\["PowerCfgValue"\] = (\d+)', block, re.S
            )
        ]
    return found


def number(block, name):
    match = re.search(rf"\b{name} = (\d+)", block)
    return int(match.group(1)) if match else None


def switch(block, name):
    """1 when the original value of a registry option means on, for the whole PC."""
    value = re.search(rf"\b{name} = (\w+)", block).group(1)
    enabled = re.search(r"EnabledValue = \[([^\]]+)\]", block).group(1)
    return [int(value in [part.strip() for part in enabled.split(",")]), None]


def group_name(name):
    plain = re.sub(r"[^A-Za-z0-9]", "", name)
    for key in (name.replace(" ", "_"), plain, name.replace(" ", "")):
        if f"SettingGroup_{key}" in TEXT:
            return TEXT[f"SettingGroup_{key}"]
    raise KeyError(name)


def main():
    options = templates()
    source = (MODELS / "PowerOptimizations.cs").read_text("utf-8-sig")
    result = []
    for block in re.split(r"\n {16}new SettingDefinition\n", source)[1:]:
        toggle = "PowerCfgSettings" not in block
        if toggle and "RegistrySettings" not in block:
            continue
        identity = re.search(r'\bId = "([^"]+)"', block).group(1)
        combo = re.search(r"ComboBox = PowerTemplates\.(\w+)", block)
        unit = re.search(r'CreateNumericRange\([^)]*"([^"]+)"\)', block)
        result.append(
            {
                "id": identity,
                "group": group_name(re.search(r'GroupName = "([^"]+)"', block).group(1)),
                "title": TEXT[f"Setting_{identity}_Name"],
                "detail": TEXT[f"Setting_{identity}_Description"],
                "unit": unit.group(1) if unit else "",
                "options": options[combo.group(1)] if combo else [],
                "recommended": switch(block, "RecommendedValue")
                if toggle
                else [
                    number(block, "RecommendedValueAC"),
                    number(block, "RecommendedValueDC"),
                ],
                "default": switch(block, "DefaultValue")
                if toggle
                else [number(block, "DefaultValueAC"), number(block, "DefaultValueDC")],
                "toggle": toggle,
                "choice": "IsSubjectivePreference = true" in block,
                "battery": "RequiresBattery = true" in block,
            }
        )
    lines = ",\n".join("  " + json.dumps(row, ensure_ascii=False) for row in result)
    TARGET.write_text(f"[\n{lines}\n]\n", "utf-8", newline="\n")
    print(f"{len(result)} settings written to {TARGET.name}")


if __name__ == "__main__":
    main()
