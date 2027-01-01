"""Wording of the Rust window: Portuguese of Portugal and sentence case.

The texts come from the original Winhance, where titles mix two styles of
capital letters and some words are Brazilian. Run this after the exporters:

    python -X utf8 extras/polish_rust_texts.py          # rewrites the three lists
    python -X utf8 extras/polish_rust_texts.py --check  # only shows what would change
"""
import json
import re
import sys
from pathlib import Path

SHELL = Path(__file__).resolve().parents[1] / "src/Winhance.Rust.Power/src/shell"

# Names of products and Windows features keep their capital letters.
NAMES = """
Explorador de Ficheiros|Painel de Controlo|Este PC|Reciclagem|Política de Grupo|Ambiente de Trabalho Remoto
Assistência Remota|Modo de Jogo|Destaque do Windows|Bloco de Notas|Sensor de Armazenamento|Sensor de Wi-Fi
Otimização da Entrega|Otimização de Entrega|Controlo de Conta de Utilizador|Gestor de Tarefas|Vista de Tarefas
Notícias e Interesses|Programa de Melhoria da Experiência do Cliente|Relatório de Erros do Windows
Experiências de Utilizador Ligado e Telemetria|Iluminação Dinâmica|Área de Transferência|Centro de Ação
Barra de Jogo|Loja Microsoft|Microsoft Store|Linha de Tempo|Bing Chat|Copilot Chat|Cocreator|AI Fabric|Image Creator|Entra|Nagle|Game DVR|Game Bar|Xbox Live|Insider|Actions Server|Peek|Blu-ray|Companion|Iniciar|Alt|Ctrl|Shift|Win|Num Lock|Enter|Tab|
aplicação Definições|nas Definições|Visualizador de Fotografias do Windows|Secção Recomendado|Centro de Notificações|Ambiente de Recuperação|Modo de Compatibilidade
Assistente de Compatibilidade de Programas|Firewall do Windows|Windows Defender|Windows Update|Windows Search
Windows Ink|Windows Hello|Windows AI|Windows Media Player|Internet Explorer|PCI Express|Link State Power Management
Menu Mostrar Mais Opções|Menu de Contexto Clássico|Definições do Windows|Conta Microsoft|Encontrar o Meu Dispositivo
Experiências Partilhadas|Sugestões da Linha de Tempo|Modo de Eficiência|Estado de Ligação|Narrador|Lupa
Teclado no Ecrã|Teclas Presas|Teclas de Filtro|Teclas de Alternância|Contraste Elevado|Suspensão Híbrida
Arranque Rápido|Modo de Espera Moderno|Reprodução Automática
Histórico de Atividades|Copilot|Recall|Click to Do|Cortana|Bing|Edge|Office|Xbox|OneDrive|Teams|Outlook|Paint
Fotografias|Widgets|Bluetooth|Wi-Fi|BitLocker|SmartScreen|PowerShell|Defender|Microsoft|Windows|Intel|AMD|NVIDIA
Razer Synapse|WhatsApp|Zoom|Chromium|Firefox|Google|Chrome|JavaScript|Superfetch|SysMain|Spooler|Store
Mostrar Base
"""
FOLDERS = "Ambiente de Trabalho|Documentos|Transferências|Música|Imagens|Vídeos"
NAMES = sorted({n for line in NAMES.strip().splitlines() for n in line.split("|")}, key=len, reverse=True)

# Brazilian words and missing spaces. Each pattern was read in every text it changes.
WORDS = [
    (r"\bCompartilhar\b", "Partilhar"), (r"\bcompartilhar\b", "partilhar"),
    (r"\bo compartilhamento\b", "a partilha"),
    (r"\bExibe\b", "Mostra"), (r"\bexibe\b", "mostra"), (r"\bexibem\b", "mostram"),
    (r"\bExibir\b", "Mostrar"), (r"\bexibir\b", "mostrar"),
    (r"\bExibição\b", "Apresentação"), (r"\bexibição\b", "apresentação"),
    (r"\bPadrão é\b", "A predefinição é"), (r"\(Padrão\)", "(Predefinição)"),
    (r"\bpadrão do Windows\b", "predefinição do Windows"),
    (r"\bcontroladores padrão\b", "controladores normais"),
    (r"\binterface padrão\b", "interface normal"),
    (r"^Controle se\b", "Controla se"),
    (r"(\d)(ms)\b", r"\1 \2"),
]


# Decisions of this fork that the original data does not have.
DETAILS = {
    # The original says what the blocked state does, but these are switches.
    "privacy-copilot-unavailable": "Permite que o Copilot esteja disponível no Windows",
    "privacy-deny-generative-ai-access": "Permite o acesso a funcionalidades de IA generativa",
    "privacy-deny-copilot-microphone": "Permite que o Copilot use o microfone",
    # What Windows itself says about these three tasks and this folder.
    "gaming-task-mare-backup": "Recolhe dados das aplicações para a cópia de segurança de aplicações e envia dados de compatibilidade à Microsoft",
    "gaming-task-startup-app": "Analisa o que abre com o Windows e avisa quando há demasiadas aplicações no arranque",
    "gaming-task-autochk-proxy": "Envia à Microsoft dados da verificação automática do disco, só para quem aderiu ao programa de melhoramento. Não verifica o disco",
    "explorer-customization-home-folder": "Mostra a página Base, com os ficheiros recentes e os favoritos, no painel de navegação",
}
TITLES = {
    "gaming-task-mare-backup": "Tarefa de recolha de dados das aplicações (MareBackup)",
    "gaming-task-startup-app": "Tarefa de aviso das aplicações de arranque",
    "gaming-task-autochk-proxy": "Tarefa de envio de dados da verificação do disco",
    "explorer-customization-home-folder": "Mostrar Base",
}
# Shorter choices, because the longer ones did not fit in their lists.
CHOICES = {
    ("power-wake-timers", 2): "Só os temporizadores importantes",
    ("multimedia-video-playback-quality-bias", 0): "Dar prioridade à poupança",
    ("multimedia-video-playback-quality-bias", 1): "Dar prioridade ao desempenho",
    ("security-uac-level", "Notificar quando as aplicações tentarem fazer alterações"): "Só quando uma aplicação altera o PC",
    ("security-uac-level", "Notificar quando as aplicações tentarem fazer alterações (sem escurecer)"): "Só aplicações, sem escurecer o ecrã",
    ("visual-effects-mode", "Deixar o Windows escolher o que é melhor para o meu computador"): "Deixar o Windows escolher",
    ("updates-policy-mode", "Apenas atualizações de segurança (recomendado)"): "Só segurança (recomendado)",
    ("updates-policy-mode", "Pausado por um longo período (retomar nas Definições)"): "Pausado (retomar nas Definições)",
    ("updates-policy-mode", "Desativado (NÃO recomendado, risco de segurança)"): "Desativado (risco de segurança)",
    ("sound-communication-ducking", "Reduzir o volume dos outros sons em 80%"): "Baixar os outros sons em 80%",
    ("sound-communication-ducking", "Reduzir o volume dos outros sons em 50%"): "Baixar os outros sons em 50%",
    ("explorer-customization-click-items", "Duplo clique para abrir um item (clique único para selecionar)"): "Duplo clique para abrir",
    ("explorer-customization-click-items", "Clique único para abrir (sublinhar títulos de ícones consistentes com o navegador)"): "Um clique, títulos sublinhados",
    ("explorer-customization-click-items", "Clique único para abrir (sublinhar títulos de ícones apenas ao apontar)"): "Um clique, sublinhar ao apontar",
    ("explorer-customization-typing-behavior", "Digitar automaticamente na caixa de pesquisa"): "Escrever na caixa de pesquisa",
    ("taskbar-multi-display-apps", "Barra de tarefas principal e barra de tarefas onde a janela está aberta"): "Na principal e onde a janela está",
    ("taskbar-multi-display-apps", "Barra de tarefas onde a janela está aberta"): "Só onde a janela está aberta",
}
# The same registry value as "show-thumbnails", with the opposite meaning.
REPEATED = ("explorer-customization-show-thumbnails",)
# The name that Windows shows for this version only. The original fits every Python.
PROGRAMS = {"external-app-python313": "Python 3.13.{version} ({arch})"}
# Newer versions of Windows gave this task another name. It runs the same program.
RENAMED_TASKS = {
    "gaming-task-compatibility-appraiser": "\\Microsoft\\Windows\\Application Experience\\Microsoft Compatibility Appraiser Exp",
}
# Less protection is a choice of the person, never advice.
NOT_ADVISED = ("security-uac-level", "security-smart-app-control", "privacy-lock-screen")
WARNINGS = {
    ("security-uac-level", 4): "AVISO: O Windows deixa de pedir autorização. Qualquer programa pode alterar o sistema sem que se aperceba.",
    ("security-smart-app-control", 0): "AVISO: O Windows deixa de bloquear aplicações não fidedignas. Voltar a ativar esta proteção pode exigir a reposição do Windows.",
    ("privacy-lock-screen", 0): "AVISO: O bloqueio do PC deixa de funcionar, incluindo Win+L. Quem tiver acesso ao teclado pode usar a sua sessão.",
}
# On a charger the original advises 100%, which keeps the processor at full speed.
ADVICE = {"processor-min-state": [0, 0]}


def sentence(text):
    """First word and names keep their capitals. Other words lose them."""
    kept = []

    def keep(match):
        kept.append(match.group(0))
        return f"\0{len(kept) - 1}\0"

    names = "|".join(re.escape(name) for name in NAMES)
    # Words between quotes are shown as Windows writes them. So are folder names.
    marked = re.sub(r"'[^']+'", keep, text)
    marked = re.sub(rf"(?<=pasta )(?:{FOLDERS})|(?:{FOLDERS})(?= em Este PC)", keep, marked)
    marked = re.sub(rf"(?<![\w-])(?:{names})(?![\w-])", keep, marked)

    def lower(match):
        before, word = match.group(1), match.group(2)
        # Acronyms, mixed case such as "OpenXR" and words after a full stop stay.
        ended = match.string[match.start() - 1] in ".!?"
        if word.isupper() or any(c.isupper() for c in word[1:]) or any(c.isdigit() for c in word) or ended:
            return match.group(0)
        return before + word[0].lower() + word[1:]

    marked = re.sub(r"(?<=\S)([ (/\"«+-]+)([A-ZÀ-Ý][\w-]*)", lower, marked)
    return re.sub("\0(\\d+)\0", lambda m: kept[int(m.group(1))], marked)


def words(text):
    for pattern, new in WORDS:
        text = re.sub(pattern, new, text)
    return text


def polish(check=False):
    changes = []

    def fix(text, case):
        new = words(text)
        if case:
            new = sentence(new)
        if new != text:
            changes.append((text, new))
        return new

    def set_to(old, new):
        if old != new:
            changes.append((str(old), str(new)))
        return new

    def save(name, data, one_per_line):
        if check:
            return
        if one_per_line:
            rows = ",\n".join("  " + json.dumps(row, ensure_ascii=False) for row in data)
            text = f"[\n{rows}\n]\n"
        else:
            text = json.dumps(data, ensure_ascii=False, indent=1) + "\n"
        (SHELL / name).write_text(text, "utf-8", newline="\n")

    def load(name):
        return json.loads((SHELL / name).read_text("utf-8"))

    tweaks = [row for row in load("tweaks.json") if row["id"] not in REPEATED]
    for row in tweaks:
        row["title"], row["group"] = fix(row["title"], True), fix(row["group"], True)
        row["detail"] = fix(row["detail"], False)
        if row["id"] in DETAILS:
            row["detail"] = set_to(row["detail"], DETAILS[row["id"]])
        if row["id"] in TITLES:
            row["title"] = set_to(row["title"], TITLES[row["id"]])
        if row["id"] in NOT_ADVISED:
            row["recommended"] = set_to(row["recommended"], None)
        for index, state in enumerate(row.get("states", [])):
            if (row["id"], index) in WARNINGS:
                state["warn"] = set_to(state.get("warn"), WARNINGS[row["id"], index])
            if "name" in state:
                name = fix(state["name"], True)
                state["name"] = set_to(name, CHOICES.get((row["id"], name), name))
            if "warn" in state:
                state["warn"] = fix(state["warn"], False)
        for old, new in RENAMED_TASKS.items():
            if row["id"] == old:
                for index, state in enumerate(row["states"]):
                    if not any(step["k"] == new for step in state["steps"]):
                        state["steps"] = set_to(state["steps"], state["steps"] + [{"do": "task", "k": new, "v": index}])
                if not any(read["task"] == new for read in row["reads"]):
                    row["reads"] = set_to(row["reads"], row["reads"] + [{"task": new}])
    catalog = load("catalog.json")
    for row in catalog:
        row["title"], row["group"] = fix(row["title"], True), fix(row["group"], True)
        row["detail"] = fix(row["detail"], False)
        row["options"] = [[value, fix(name, True)] for value, name in row["options"]]
        row["options"] = [[value, set_to(name, CHOICES.get((row["id"], value), name))] for value, name in row["options"]]
        if row["id"] in ADVICE:
            row["recommended"] = set_to(row["recommended"], ADVICE[row["id"]])
    apps = load("apps.json")
    for row in apps:
        if row["id"] in PROGRAMS:
            row["uninstall_name"] = set_to(row["uninstall_name"], PROGRAMS[row["id"]])
        row["group"], row["detail"] = fix(row["group"], True), fix(row["detail"], False)
    return changes, lambda: (save("tweaks.json", tweaks, True), save("catalog.json", catalog, True), save("apps.json", apps, True))


if __name__ == "__main__":
    check = "--check" in sys.argv
    changes, save = polish(check)
    seen = dict(changes)
    for old, new in seen.items():
        print(f"{old}\n  -> {new}")
    print(len(seen), "different texts change")
    if not check:
        save()
