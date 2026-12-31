#!/usr/bin/env bash
# A false Gecko window that gives the focus to a field and, right after it, to an empty panel that
# nobody knew. The reader has to say the field, as when Thunderbird opens its spelling window.
# Usage, in the VM: check-empty-panel.sh <repository> <new output folder>
# With WITHOUT_PANEL=1 only the field gets the focus, to see that the check itself works. With
# AGAIN=1 the panel, whose answers are slow, says once more that it has the focus.
set -euo pipefail
code=$(cd "$1" && pwd)
mkdir -p "$2"
output=$(cd "$2" && pwd)
export BLINDTEXT_SCRIPTS="$code/scripts"
lab=$(mktemp -d "$output/lab.XXXX")
for source in "$code"/scripts/*; do
    [ "${source##*/}" = benchmark-fake-application.py ] || ln -s "$source" "$lab/"
done
cat >"$lab/benchmark-fake-application.py" <<'PY'
import importlib.util
import os
import sys
from pathlib import Path

path = Path(os.environ["BLINDTEXT_SCRIPTS"]) / "benchmark-fake-application.py"
spec = importlib.util.spec_from_file_location("fake_application", path)
fake = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = fake
spec.loader.exec_module(fake)
GLib = fake.GLib
FOCUSED, ENTRY, PANEL = 1 << 12, 79, 39
AGAIN = bool(os.environ.get("AGAIN"))


class GeckoWindow(fake.ApplicationFalse):
    def __init__(self, *arguments):
        super().__init__(*arguments)
        self.field, self.panel = self.focusable[:2]
        self.field.role, self.field.object_name, self.field.states_extra = ENTRY, "Campo", FOCUSED
        self.panel.role, self.panel.object_name, self.panel.states_extra = PANEL, "", FOCUSED
        # nobody knows them before their focus
        self.ancestors_outside_of_cache = (self.field.file_path, self.panel.file_path)

    def property_application(self, *question):
        if question[-1] == "ToolkitName":
            return GLib.Variant("s", "Gecko")
        return super().property_application(*question)

    def method_accessible(self, connection, sender, path, interface, method, parameters, reply):
        if method == "GetAttributes" and path == self.panel.file_path:
            reply.return_value(GLib.Variant("(a{ss})", ({"toolkit": "gtk"},)))
            return
        question = (connection, sender, path, interface, method, parameters, reply)
        if AGAIN and path == self.panel.file_path:
            GLib.timeout_add(80, self.answer_late, question)
            return
        super().method_accessible(*question)

    def answer_late(self, question):
        super().method_accessible(*question)
        return GLib.SOURCE_REMOVE

    def focus(self, target):
        body = GLib.Variant("(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {}))
        self.application_layer.emit_signal(
            None, target.file_path, "org.a11y.atspi.Event.Object", "StateChanged", body)
        self.application_layer.flush_sync(None)
        return GLib.SOURCE_REMOVE

    # Both focuses go out together, and nothing comes after them.
    def emit(self):
        for target in (self.field, self.panel)[:1 if os.environ.get("WITHOUT_PANEL") else 2]:
            self.focus(target)
        if AGAIN:
            GLib.timeout_add(20, self.focus, self.panel)
        self.dispatched = 2
        Path(os.environ["EMITTED"]).write_text("both focuses\n", encoding="utf-8")
        GLib.timeout_add(2500, self.complete)
        return GLib.SOURCE_REMOVE


fake.ApplicationFalse = GeckoWindow
fake.main()
PY
export EMITTED="$output/emitted"
measured=0
timeout -k 5 60 "$lab/synthetic-benchmark.sh" --escenario frio --eventos 2 --pausa-ms 300 --jitter-ms 0 \
    --salida "$output/run.txt" --binario "${READER:-$code/target/debug/blindtext}" >"$output/run.log" 2>&1 || measured=$?
grep '^dicho:' "$output/run.txt" || echo "nothing was said"
[ "$measured" -eq 0 ] || { tail -3 "$output/run.log"; exit "$measured"; }
[ -s "$EMITTED" ] || { echo "the application did not send its focuses"; exit 1; }
# without the panel this is only a comparison, and not the check
[ -z "${WITHOUT_PANEL:-}" ] || { echo "comparison without the panel"; exit 3; }
grep -q '^dicho:.*Campo, campo de texto' "$output/run.txt" && ! grep -q '^dicho:.*panel' "$output/run.txt"
