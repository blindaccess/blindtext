from __future__ import annotations

import json
from typing import Any

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


# Records the box the provider offers for the test text.
def component_bounds(accessible: Atspi.Accessible) -> list[Any] | None:
    component = accessible.get_component_iface()
    if component is None:
        return None
    bounds = Atspi.Component.get_extents(component, Atspi.CoordType.WINDOW)
    return [bounds.x, bounds.y, bounds.width, bounds.height]


# Records the indices the provider assigns to its object characters.
def embedded_offsets(accessible: Atspi.Accessible, text: str | None) -> list[list[int]]:
    if not text or "\ufffc" not in text:
        return []
    hypertext = accessible.get_hypertext_iface()
    if hypertext is None:
        return []
    return [
        [index, Atspi.Hypertext.get_link_index(hypertext, index)]
        for index, character in enumerate(text)
        if character == "\ufffc"
    ]


# Describes the text exposed by the bench's small document.
def document_tree(accessible: Atspi.Accessible, depth: int = 0) -> dict[str, Any] | None:
    if depth == 8:
        return None
    role = accessible.get_role()
    text = accessible.get_text_iface()
    value = None
    if role == Atspi.Role.PASSWORD_TEXT:
        return {"role": accessible.get_role_name()}
    if text is not None:
        count = Atspi.Text.get_character_count(text)
        value = Atspi.Text.get_text(text, 0, min(count, 160)) if count > 0 else ""
    children = (
        accessible.get_child_at_index(index)
        for index in range(min(accessible.get_child_count(), 20))
    )
    return {
        "role": accessible.get_role_name(),
        "name": accessible.get_name(),
        "text": value,
        "bounds": component_bounds(accessible) if value else None,
        "embedded": embedded_offsets(accessible, value),
        "children": [document_tree(child, depth + 1) for child in children if child is not None],
    }


# Tells whether every text of the tree has its place in the window.
def is_placed(tree: dict[str, Any] | None) -> bool:
    if tree is None:
        return True
    bounds = tree.get("bounds")
    is_text = tree["role"] == "paragraph" and bounds is not None
    return (not is_text or bounds[2] > 0) and all(map(is_placed, tree.get("children", [])))


# Records the tree once the browser has given its places, or as it is after a while without them.
def record(source: Atspi.Accessible, attempts: int) -> bool:
    try:
        tree = document_tree(source)
        if attempts > 0 and not is_placed(tree):
            GLib.timeout_add(100, record, source, attempts - 1)
        else:
            print(json.dumps({"document": tree}, ensure_ascii=False), flush=True)
    except (GLib.Error, TypeError) as error:
        print(f"probe: {error}", flush=True)
    return False


# Records the page tree when focusing its home button.
def focused(event: Atspi.Event) -> None:
    try:
        source = event.source
        if not event.detail1 or source.get_name() != "Comenzar la revisión":
            return
        for _ in range(32):
            if source is None:
                return
            if source.get_role() == Atspi.Role.DOCUMENT_WEB:
                record(source, 30)
                return
            source = source.get_parent()
    except (GLib.Error, TypeError) as error:
        print(f"probe: {error}", flush=True)


Atspi.init()
listener = Atspi.EventListener.new(focused)
listener.register("object:state-changed:focused")
Atspi.event_main()
