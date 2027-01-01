"""Collects the AT-SPI attributes of the virtual member when it gets the focus."""

from __future__ import annotations

import json

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi


# Stores the values the browser published for the focused object.
def focused(event: Atspi.Event) -> None:
    source = event.source
    if event.detail1 and source.get_name() == "Valle virtual":
        print(json.dumps({"virtual": source.get_attributes()}, ensure_ascii=False), flush=True)


Atspi.init()
listener = Atspi.EventListener.new(focused)
listener.register("object:state-changed:focused")
Atspi.event_main()
