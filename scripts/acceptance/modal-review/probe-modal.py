"""Record how the provider identifies the focused control's dialog."""

from __future__ import annotations

import json

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi


# Follow the fixture's focus to the dialog ancestor.
def focused(event: Atspi.Event) -> None:
    if not event.detail1:
        return
    name = event.source.get_name()
    if name not in {"Open review dialog", "Close review dialog"}:
        return
    print(json.dumps({"focus": name}), flush=True)
    if name != "Close review dialog":
        return
    parent = event.source.get_parent()
    for _ in range(16):
        if parent is None:
            break
        print(
            json.dumps(
                {
                    "role": parent.get_role_name(),
                    "name": parent.get_name(),
                    "modal": parent.get_state_set().contains(Atspi.StateType.MODAL),
                    "attributes": parent.get_attributes(),
                }
            ),
            flush=True,
        )
        if parent.get_role() == Atspi.Role.DOCUMENT_WEB:
            break
        parent = parent.get_parent()


# Observe focus on the private browser bus.
Atspi.init()
listener = Atspi.EventListener.new(focused)
listener.register("object:state-changed:focused")
Atspi.event_main()
