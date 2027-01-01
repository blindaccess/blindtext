#!/usr/bin/env bash
set -euo pipefail

# Run a private offline mail account inside the text bench.
root=$(realpath -e "$1")
output=$(realpath -e "$2")
MAIL_BINARY=$(realpath -e "$5")
export MAIL_BINARY
export BLINDTEXT_SCRIPTS="$root/scripts" BLINDTEXT_PREFIJO_ATSPI=/usr
export BLINDTEXT_REGISTRAR_DICHOS="$output/reader.speech"
lab="$output/lab"
mkdir "$lab"
case "${6:-plain}" in
    replace) touch "$lab/replace" "$lab/spelling" ;;
    spelling) touch "$lab/spelling" ;;
    # Only open the spelling window, and keep what Thunderbird tells about it.
    window) touch "$lab/window" ;;
    html) touch "$lab/html" ;;
    # Select after each letter: Thunderbird tells it before it can answer about it.
    selection) touch "$lab/html" "$lab/selection" ;;
    plain) ;;
    *) exit 2 ;;
esac
for source in "$root"/scripts/*; do
    case "${source##*/}" in
        drive-text.py|test-application-gtk.py) ;;
        *) ln -s "$source" "$lab/" ;;
    esac
done

# Seed two messages and a local identity without an outgoing server.
cat >"$lab/test-application-gtk.py" <<'PY'
import json
import os
from pathlib import Path
import time

profile = Path(os.environ["XDG_RUNTIME_DIR"]) / "mail-profile"
folder = profile / "Mail" / "Local Folders"
folder.mkdir(parents=True)
settings = {
    "spellchecker.dictionary": "en-US",
    "mail.accountmanager.accounts": "account1",
    "mail.accountmanager.defaultaccount": "account1",
    "mail.accountmanager.localfoldersserver": "server1",
    "mail.account.account1.server": "server1",
    "mail.account.account1.identities": "id1",
    "mail.identity.id1.fullName": "Reader Test",
    "mail.identity.id1.useremail": "reader@example.invalid",
    "mail.identity.id1.valid": True,
    "mail.identity.id1.compose_html": Path(__file__).with_name("html").exists(),
    "mail.html_compose": Path(__file__).with_name("html").exists(),
    "mail.server.server1.type": "none",
    "mail.server.server1.hostname": "Local Folders",
    "mail.server.server1.name": "Local Folders",
    "mail.server.server1.userName": "nobody",
    "mail.server.server1.directory": str(folder),
    "mail.server.server1.directory-rel": "[ProfD]Mail/Local Folders",
    "mail.server.server1.login_at_startup": False,
    "mail.shell.checkDefaultClient": False,
    "mailnews.start_page.enabled": False,
    "mailnews.start_page_override.mstone": "ignore",
    "mail.provider.enabled": False,
    "mailnews.default_sort_order": 1,
    "mailnews.default_view_flags": 0,
    "datareporting.policy.dataSubmissionEnabled": False,
}
with (profile / "user.js").open("w") as stream:
    for key, value in settings.items():
        print(f'user_pref("{key}", {json.dumps(value)});', file=stream)

# Leave real profiles and mailboxes untouched.
with (folder / "Inbox").open("w") as stream:
    for index, (subject, body) in enumerate([
        ("Morning service", "Platform seven is open."),
        ("Evening service", "Harbor station closes at nine.\nUse the west entrance."),
    ], start=1):
        print(f"""From sender@example.invalid Mon Jan  1 10:0{index}:00 2024
From: Station <sender@example.invalid>
To: Reader Test <reader@example.invalid>
Subject: {subject}
Date: Mon, 1 Jan 2024 10:0{index}:00 +0000
Message-ID: <train{index}@example.invalid>
Content-Type: text/plain; charset=UTF-8

{body}
""", file=stream)

# Launch the unpacked Debian binary without remote account access.
with open(os.environ["PASO_ARCHIVO"], "a") as stream:
    print(f"{time.monotonic_ns()} texto-ventana", file=stream)
binary = os.environ["MAIL_BINARY"]
os.environ.update(MOZ_ENABLE_WAYLAND="1", GNOME_ACCESSIBILITY="1")
os.execv(binary, [binary, "-no-remote", "-offline", "-profile", str(profile)])
PY

# Move between the folder list, messages, reading pane and reply editor.
cat >"$lab/drive-text.py" <<'PY'
from importlib import import_module
import os
import sys
import subprocess
from pathlib import Path

sys.path.insert(0, os.environ["BLINDTEXT_SCRIPTS"])
driver = import_module("drive-text")
STEPS = []


# Open the spelling dialog on a synthetic typo and return to the draft.
def check_spelling(fifo):
    for character in "helllo":
        driver.transmit_message(fifo, f"tecla {ord(character):x}")
        driver.wait_until_ready(200)
    for order in ("pulsar FFE3", "pulsar FFE1", "tecla 70", "soltar FFE1", "soltar FFE3"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(2200)

    folder = Path(__file__).parent
    with (folder.parent / "dialog.txt").open("w") as stream:
        subprocess.run([sys.executable, folder / "dialog.py"], stdout=stream, timeout=12, check=True)
    keys = ("FF09", "FF09", "FF54", "FF09", "FF09", "FF09", "FF09", "FF09", "FF1B")
    if (folder / "replace").exists():
        keys = ("FF09", "FF09", "FF54", "FF52", "FF09", "20", "FF1B")
    for key in keys:
        if key == "FF1B":
            with (folder.parent / "focus.txt").open("w") as stream:
                monitor = subprocess.Popen([sys.executable, folder / "focus.py"], stdout=stream)
            driver.wait_until_ready(800)
        driver.transmit_message(fifo, f"tecla {key}")
        driver.wait_until_ready(700)
        driver.with_reader(fifo, driver.TABULATOR)
        driver.wait_until_ready(800)
    monitor.wait(timeout=10)
    # Inspect the active window after closing the spelling check.
    with (folder.parent / "after.txt").open("w") as stream:
        subprocess.run([sys.executable, folder / "dialog.py"], stdout=stream, timeout=12, check=True)
    driver.transmit_message(fifo, "tecla FF57")
    driver.wait_until_ready(800)
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(900)
    for key in ("20", "61", "62", "63"):
        driver.transmit_message(fifo, f"tecla {key}")
        driver.wait_until_ready(400)
    # Select the last line of the unsent draft.
    driver.wait_until_ready(1200)
    driver.note(STEPS[0], "select-draft")
    for order in ("pulsar FFE1", "tecla FF50", "soltar FFE1"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(1000)
    with (folder.parent / "reply.txt").open("w") as stream:
        subprocess.run([sys.executable, folder / "selection.py"], stdout=stream, timeout=12, check=True)
    driver.note(STEPS[0], "ask-selection")
    driver.with_reader(fifo, 0x73)
    driver.wait_until_ready(1200)
    driver.note(STEPS[0], "after-selection")
    driver.with_reader(fifo, driver.KEY_Q)


# Open the spelling window of a reply as soon as the typo is written, and leave.
def open_spelling_window(fifo):
    folder = Path(__file__).parent
    for key in ("FFC3", "FFC3", "FFC3", "FF50", "FF53", "FF54", "FF0D", "FFC3", "FF50", "FF54"):
        driver.transmit_message(fifo, f"tecla {key}")
        driver.wait_until_ready(700)
    for order in ("pulsar FFE3", "tecla 72", "soltar FFE3"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(4500)
    for character in "helllo":
        driver.transmit_message(fifo, f"tecla {ord(character):x}")
        driver.wait_until_ready(200)
    with (folder.parent / "window-events.txt").open("w") as stream:
        monitor = subprocess.Popen([sys.executable, folder / "window.py"], stdout=stream)
    driver.wait_until_ready(800)
    for order in ("pulsar FFE3", "pulsar FFE1", "tecla 70", "soltar FFE1", "soltar FFE3"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(4000)
    monitor.wait(timeout=10)
    with (folder.parent / "dialog.txt").open("w") as stream:
        subprocess.run([sys.executable, folder / "dialog.py"], stdout=stream, timeout=12, check=True)
    driver.transmit_message(fifo, "tecla FF1B")
    driver.wait_until_ready(1200)
    driver.with_reader(fifo, driver.KEY_Q)


# Write or delete a letter, select the line and leave the selection, many times.
def select_many_times(fifo):
    for turn in range(40):
        driver.transmit_message(fifo, "tecla 64" if turn % 2 == 0 else "tecla FF08")
        driver.wait_until_ready(260)
        for order in ("pulsar FFE1", "tecla FF50", "soltar FFE1"):
            driver.transmit_message(fifo, order)
        driver.wait_until_ready(260)
        driver.transmit_message(fifo, "tecla FF57")
        driver.wait_until_ready(260)
    driver.with_reader(fifo, driver.KEY_Q)


# Ask for focus after each navigation step.
def steps(fifo, output, _interval_ms):
    STEPS.append(output)
    driver.wait_until_ready(10000)
    if Path(__file__).with_name("window").exists():
        return open_spelling_window(fifo)
    for key in ("FFC3", "FFC3", "FFC3", "FF50", "FF53", "FF54", "FF0D", "FFC3", "FF50", "FF54", "FFC3", "FF54"):
        driver.transmit_message(fifo, f"tecla {key}")
        driver.wait_until_ready(800)
        driver.with_reader(fifo, driver.TABULATOR)
        driver.wait_until_ready(850)
    # Read from the beginning of the message and open an unsent reply.
    driver.transmit_message(fifo, "tecla FF52")
    driver.wait_until_ready(1500)
    for order in ("pulsar FFE3", "tecla 72", "soltar FFE3"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(4500)
    driver.with_reader(fifo, driver.TABULATOR)
    driver.wait_until_ready(1500)
    if Path(__file__).with_name("spelling").exists():
        return check_spelling(fifo)
    # Select the draft for speech without sending or saving it.
    for key in ("61", "62", "63"):
        driver.transmit_message(fifo, f"tecla {key}")
        driver.wait_until_ready(650)
    if Path(__file__).with_name("selection").exists():
        return select_many_times(fifo)
    driver.note(STEPS[0], "select-draft")
    for order in ("pulsar FFE1", "tecla FF50", "soltar FFE1"):
        driver.transmit_message(fifo, order)
    driver.wait_until_ready(1200)
    driver.note(STEPS[0], "ask-selection")
    driver.with_reader(fifo, 0x73)
    driver.wait_until_ready(1800)
    driver.note(STEPS[0], "after-selection")
    # Observe the selection only after the reader has spoken.

    folder = Path(__file__).parent
    if (folder / "html").exists():
        with (folder.parent / "selection.txt").open("w") as stream:
            subprocess.run([sys.executable, folder / "selection.py"], stdout=stream, timeout=12, check=True)
    # Shrink and extend the selection within the same paragraph.
    for key in ("FF53", "FF50"):
        for order in ("pulsar FFE1", f"tecla {key}", "soltar FFE1"):
            driver.transmit_message(fifo, order)
        driver.wait_until_ready(1100)
    driver.transmit_message(fifo, "tecla FF53")
    driver.wait_until_ready(500)
    driver.transmit_message(fifo, "tecla FF0D")
    driver.wait_until_ready(900)
    driver.transmit_message(fifo, "tecla FF52")
    driver.wait_until_ready(1500)
    driver.with_reader(fifo, driver.KEY_Q)


driver.steps = steps
raise SystemExit(driver.main())
PY

# Watch the focus events around Escape.
cat >"$lab/focus.py" <<'PY'
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

Atspi.init()
def event(item):
    print(item.type, item.source.path, item.detail1, item.source.get_role_name(), item.source.get_name())
listener = Atspi.EventListener.new(event)
for name in ("object:state-changed:focused", "window:activate", "window:deactivate", "object:state-changed:active"):
    listener.register(name)
GLib.timeout_add(3500, Atspi.event_quit)
Atspi.event_main()
PY

# Write the hour and the name of each object that changes while the spelling window opens.
cat >"$lab/window.py" <<'PY'
import time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

Atspi.init()
def event(item):
    try:
        name, role = item.source.get_name(), item.source.get_role_name()
    except GLib.Error as error:
        name, role = str(error), "?"
    print(f"{time.monotonic() * 1000:.1f}", item.type, item.source.path.rpartition("/")[2], item.detail1, role, repr(name),
          repr(item.any_data) if isinstance(item.any_data, str) else "", flush=True)
    if item.type == "object:state-changed:focused" and name == "Replace with:":
        for _ in range(4):
            child = item.source.get_parent().get_child_at_index(1)
            print(f"{time.monotonic() * 1000:.1f}", "second child", child and (child.get_role_name(), child.get_name(), child.get_attributes()))
            time.sleep(0.01)
listener = Atspi.EventListener.new(event)
for name in ("object:state-changed:focused", "object:state-changed:showing", "object:property-change:accessible-name",
             "object:children-changed", "object:text-changed", "window:activate"):
    listener.register(name)
GLib.timeout_add(4200, Atspi.event_quit)
Atspi.event_main()
PY

# Inspect only the spelling window in the test profile.
cat >"$lab/dialog.py" <<'PY'
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

Atspi.init()
desktop = Atspi.get_desktop(0)
for index in range(desktop.get_child_count()):
    app = desktop.get_child_at_index(index)
    if "thunderbird" not in app.get_name().lower():
        continue
    for item in range(app.get_child_count()):
        window = app.get_child_at_index(item)
        print(window.get_role_name(), window.get_name(), window.get_state_set().contains(Atspi.StateType.ACTIVE))
        if "Spelling" not in window.get_name():
            continue
        pending = [window]
        while pending:
            node = pending.pop()
            print(node.path, node.get_role_name(), repr(node.get_name()), node.get_attributes())
            pending.extend(node.get_child_at_index(i) for i in reversed(range(node.get_child_count())))
PY

# Inspect the synthetic reply inside the isolated mail session.
cat >"$lab/selection.py" <<'PY'
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

Atspi.init()
desktop = Atspi.get_desktop(0)
pending = [(desktop.get_child_at_index(index), False) for index in range(desktop.get_child_count())]
for _ in range(2500):
    if not pending:
        break
    node, editor = pending.pop()
    if node is None:
        continue
    try:
        if node.get_role_name() == "application" and "thunderbird" not in node.get_name().lower():
            continue
        editor = editor or node.get_name() == "Message body"
        pending.extend((node.get_child_at_index(index), editor)
                       for index in reversed(range(node.get_child_count())))
        if not editor or "Text" not in node.get_interfaces():
            continue
        print(node.path, node.get_role_name(), repr(Atspi.Text.get_text(node, 0, -1)[:80]))
        for index in range(Atspi.Text.get_n_selections(node)):
            selection = Atspi.Text.get_selection(node, index)
            print("selection", selection.start_offset, selection.end_offset)
        # Compare document endpoints to the selected paragraph.
        if "Document" in node.get_interfaces():
            print("document selections")
            for selection in Atspi.Document.get_text_selections(node) or []:
                print(selection.start_object.path, selection.start_offset,
                      selection.end_object.path, selection.end_offset)
    except GLib.Error as error:
        print(error)
PY

# Require the reader to exit normally and speak message content.
timeout -k 10s 105s "$lab/measure-text.sh" --modo pasos --tecla-lector "$3" \
    --binario "$4" --salida "$output/run" >"$output/run.log" 2>&1
grep -Fxq 0 "$output/run.estado"
if [[ -e "$lab/window" ]]; then
    grep -q "Palabra mal escrita, helllo" "$BLINDTEXT_REGISTRAR_DICHOS"
    exit
fi
if [[ -e "$lab/selection" ]]; then
    python3 -I "$root/scripts/acceptance/lib/judge.py" mail-selection "$BLINDTEXT_REGISTRAR_DICHOS"
    exit
fi
# The selection is said when it is made, and again when it is asked for.
python3 -I "$root/scripts/acceptance/lib/judge.py" mail-asked-selection "$BLINDTEXT_REGISTRAR_DICHOS" "$output/run"
if [[ -e "$lab/spelling" ]]; then
    expected=helllo
    if [[ -e "$lab/replace" ]]; then
        expected=hello
        grep -q "Close, botón" "$BLINDTEXT_REGISTRAR_DICHOS"
    fi
    grep -q "Write: Re: Evening service - Thunderbird True" "$output/after.txt"
    awk -v expected="$expected" '/Palabra mal escrita, helllo/ { first=NR }
         /hello, elemento de lista, seleccionado/ && first { second=NR }
         /hell lo, elemento de lista, seleccionado/ && second { previous=NR }
         /Replace, botón/ && previous { draft=NR }
         /Message body.*editable/ && draft { editor=NR }
         $0 ~ ("Seleccionado, " expected " abc$") && editor { body++ }
         /Station wrote|Sin selección/ && first { marker=1 }
         END { exit body < 2 || marker }' "$BLINDTEXT_REGISTRAR_DICHOS"
    exit
fi
awk '/Morning service/ { first=NR }
     /Evening service/ && first { second=NR }
     /Use the west entrance/ && second { body=NR }
     /Harbor station closes at nine/ && body { previous=NR }
     /Message body.*editable/ && previous { editor=NR }
     /Seleccionado, abc$/ && editor { draft++ }
     /￼/ && editor { marker=1 }
     /Un carácter fuera de la selección$|Seleccionado, bc$/ && draft >= 2 { reduced=1 }
     /Seleccionado, a$/ && reduced { extended=1 }
     /(^|[^0-9.,])3 caracteres fuera de la selección$/ && extended { cleared=1 }
     END { exit !cleared || marker }' "$BLINDTEXT_REGISTRAR_DICHOS"
