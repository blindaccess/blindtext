"""Print the accessibility events of the browser that can carry a notice."""

from __future__ import annotations

import json
from typing import Any

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

EVENTS = (
    "object:state-changed:showing",
    "object:children-changed:add",
    "object:text-changed:insert",
)
ATTRIBUTES = ("live", "atomic", "relevant", "container-live", "container-atomic")


# Describe one object without failing if it has already gone.
def describe(source: Atspi.Accessible) -> dict[str, Any]:
    attributes = source.get_attributes()
    text = source.get_text_iface()
    return {
        "role": source.get_role_name(),
        "name": source.get_name(),
        "text": text and Atspi.Text.get_text(text, 0, -1),
        "attributes": {key: attributes[key] for key in ATTRIBUTES if key in attributes},
    }


# Print one event of the browser.
def observe(event: Atspi.Event) -> None:
    try:
        application = event.source.get_application().get_name().casefold()
        if not any(browser in application for browser in ("firefox", "chromium")):
            return
        value = event.any_data
        if isinstance(value, Atspi.Accessible):
            value = describe(value)
        report = {
            "event": event.type,
            "detail": event.detail1,
            "source": describe(event.source),
            "value": value,
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
    except (GLib.Error, AttributeError, TypeError) as error:
        print(f"probe: {error}", flush=True)


listener = Atspi.EventListener.new(observe)
for name in EVENTS:
    listener.register(name)
Atspi.event_main()
