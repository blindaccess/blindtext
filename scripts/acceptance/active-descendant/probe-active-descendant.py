from __future__ import annotations

import json

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


# Records the descendant announced as a list or focus change.
def observe(event: Atspi.Event) -> None:
    try:
        child = event.any_data if event.type == "object:active-descendant-changed" else event.source
        if not isinstance(child, Atspi.Accessible):
            return
        parent = child.get_parent()
        if parent is not None and parent.get_name() == "Materiales del taller":
            print(
                json.dumps(
                    {"event": event.type, "child": child.get_name(), "detail": event.detail1},
                    ensure_ascii=False,
                ),
                flush=True,
            )
    except GLib.Error as error:
        print(f"probe: {error}", flush=True)


Atspi.init()
listener = Atspi.EventListener.new(observe)
listener.register("object:active-descendant-changed")
listener.register("object:state-changed:focused")
Atspi.event_main()
