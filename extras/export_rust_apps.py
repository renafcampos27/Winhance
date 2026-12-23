"""Build the native window's app list from the original definitions.

Usage: python -X utf8 extras/export_rust_apps.py <definitions.json>
See export_rust_options.py for how to create definitions.json.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src/Winhance.Rust.Power/src/shell/apps.json"
LISTS = [
    ("WindowsAppDefinitions.GetWindowsApps", "windows"),
    ("CapabilityDefinitions.GetWindowsCapabilities", "feature"),
    ("OptionalFeatureDefinitions.GetWindowsOptionalFeatures", "feature"),
    ("ExternalAppDefinitions.GetExternalApps", "other"),
]
GROUPS = {
    "3D/Mixed Reality": "3D e realidade mista", "Bing/Search": "Bing e pesquisa",
    "Camera/Media": "Câmara e multimédia", "Media": "Câmara e multimédia",
    "System Utilities": "Sistema", "System Tools": "Sistema", "System": "Sistema",
    "Support": "Sistema", "Store": "Sistema", "Utilities": "Sistema", "Security": "Sistema",
    "Development": "Desenvolvimento", "Communication": "Comunicação", "Social": "Comunicação",
    "Phone": "Comunicação", "Office": "Office", "Graphics": "Imagem", "Automation": "Produtividade",
    "Productivity": "Produtividade", "Games": "Jogos e Xbox", "AI": "Inteligência artificial",
    "Browsers": "Navegadores", "Browser": "Navegadores", "Networking": "Rede",
    "Virtualization": "Virtualização", "Document Viewers": "Documentos",
    "Messaging, Email & Calendar": "Mensagens, correio e calendário",
    "Online Storage & Backup": "Nuvem e cópias", "Multimedia (Audio & Video)": "Áudio e vídeo",
    "Imaging": "Imagem", "Customization Utilities": "Personalização", "Gaming": "Jogos",
    "Compression": "Compressão", "File & Disk Management": "Ficheiros e discos",
    "Remote Access": "Acesso remoto", "Optical Disc Tools": "CD, DVD e Blu-ray",
    "Other Utilities": "Outros utilitários", "Privacy & Security": "Privacidade e segurança",
    "Development Apps": "Desenvolvimento", "Runtimes & Dependencies": "Componentes para aplicações",
}
# Servicing package of each capability. It can be read without administrator rights.
PACKAGES = {
    "Browser.InternetExplorer": "Microsoft-Windows-InternetExplorer-Optional-Package~",
    "Microsoft.Windows.PowerShell.ISE": "Microsoft-Windows-PowerShell-ISE-FOD-Package~",
    "App.Support.QuickAssist": "Microsoft-Windows-QuickAssist-Package~",
    "App.StepsRecorder": "Microsoft-Windows-StepsRecorder-Package~",
    "Media.WindowsMediaPlayer": "Microsoft-Windows-MediaPlayer-Package~",
    "Microsoft.Windows.WordPad": "Microsoft-Windows-WordPad-FoD-Package~",
    "Microsoft.Windows.Notepad": "Microsoft-Windows-Notepad-FoD-Package~",
    "Microsoft.Windows.MSPaint": "Microsoft-Windows-MSPaint-FoD-Package~",
    "OpenSSH.Client": "OpenSSH-Client-Package~",
    "OpenSSH.Server": "OpenSSH-Server-Package~",
}


def main():
    data = json.loads(Path(sys.argv[1]).read_text("utf-8"))
    texts = {}
    for line in (ROOT / "extras/app-texts-pt.txt").read_text("utf-8").splitlines():
        if line and not line.startswith("#"):
            identity, name, detail = line.split("|")
            texts[identity] = (name, detail)
    result, seen = [], set()
    for key, kind in LISTS:
        for item in data[key]["Items"]:
            identity = item["Id"]
            seen.add(identity)
            if identity.startswith("external-app-vcredist"):
                name, detail = "", "Necessário para aplicações feitas com esta versão do Visual C++"
            else:
                name, detail = texts[identity]
            row = {
                "id": identity,
                "kind": kind,
                "group": GROUPS[item["GroupName"]],
                "name": name or item["Name"],
                "detail": detail,
            }
            fields = [
                ("registered", "Name" if kind == "other" else ""),
                ("packages", "AppxPackageName"),
                ("winget", "WinGetPackageId"),
                ("store", "MsStoreId"),
                ("capability", "CapabilityName"),
                ("feature", "OptionalFeatureName"),
                ("uninstall_name", "RegistryDisplayName"),
                ("uninstall_key", "RegistrySubKeyName"),
                ("paths", "DetectionPaths"),
                ("installer", "WinGetInstallerOverride"),
                ("site", "WebsiteUrl"),
            ]
            for ours, theirs in fields:
                if item.get(theirs):
                    row[ours] = item[theirs]
            if identity.startswith("external-app-vcredist-2015-2022"):
                # Newer versions are listed as "v14", so only the winget name is reliable.
                del row["uninstall_name"]
            if "capability" in row:
                row["servicing"] = PACKAGES[row["capability"]]
            if not item.get("CanBeReinstalled"):
                row["final"] = True
            if item.get("RequiresReboot"):
                row["reboot"] = True
            result.append(row)
    assert not set(texts) - seen, set(texts) - seen
    lines = ",\n".join("  " + json.dumps(row, ensure_ascii=False) for row in result)
    OUT.write_text(f"[\n{lines}\n]\n", "utf-8", newline="\n")
    print(len(result), "apps written")


if __name__ == "__main__":
    main()
