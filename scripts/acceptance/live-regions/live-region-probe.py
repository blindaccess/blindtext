from __future__ import annotations

import json
from typing import Any

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

ATTRIBUTES = (
    "id",
    "live",
    "atomic",
    "relevant",
    "container-live",
    "container-atomic",
    "container-relevant",
    "container-busy",
)


# Records each source's attributes and the text received in the signal.
def observe(event: Atspi.Event) -> None:
    try:
        source = event.source
        application = source.get_application().get_name()
        if not any(browser in application.casefold() for browser in ("firefox", "chromium")):
            return
        attributes = source.get_attributes()
        payload = event.any_data
        if isinstance(payload, Atspi.Accessible):
            payload = {
                "role": payload.get_role_name(),
                "name": payload.get_name(),
                "text": text_of(payload),
            }
        report = {
            "event": event.type,
            "role": source.get_role_name(),
            "name": source.get_name(),
            "attributes": {key: attributes[key] for key in ATTRIBUTES if key in attributes},
            "text": text_of(source),
            "web_document": web_document_of(source),
            "payload": payload,
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
    except (GLib.Error, TypeError) as error:
        print(f"probe: {error}", flush=True)


# Finds the real web document that contains the signal's source.
def web_document_of(source: Atspi.Accessible) -> dict[str, Any] | None:
    for _ in range(32):
        if source is None:
            return None
        role = source.get_role()
        if role == Atspi.Role.DOCUMENT_WEB:
            return {"role": int(role), "name": source.get_name()}
        source = source.get_parent()
    return None


# Reads the full text only for the objects that publish that interface.
def text_of(source: Atspi.Accessible) -> str | None:
    text = source.get_text_iface()
    return Atspi.Text.get_text(text, 0, -1) if text is not None else None


Atspi.init()
listener = Atspi.EventListener.new(observe)
listener.register("object:text-changed")
listener.register("object:children-changed")
listener.register("object:property-change:accessible-name")
listener.register("object:announcement")
print("probe: ready", flush=True)
Atspi.event_main()
