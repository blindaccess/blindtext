"""What the reader has to say in each step of the checks with a key for each answer.

What was already said before a key is not its answer, whatever the order of the phrases is.
"""

from __future__ import annotations

import sys
from itertools import pairwise

from heard import CLOSED, Session, expect, require


# Every step brings its phrases, which may be in one answer or in several, and in their order.
def answers_in_steps(session: Session, expected: dict[str, tuple[str, ...]]) -> None:
    for step, phrases in expected.items():
        said = "\n".join(session.during(step)).lower()
        position = 0
        for phrase in phrases:
            place = said.find(phrase.lower(), position)
            require(place >= 0, f"{step}: {phrase!r} is not in {session.during(step)}")
            position = place + len(phrase)


def closes(session: Session) -> None:
    require(session.texts()[-1:] == [CLOSED], "the reader did not say that it closed")


# The arrows change the active option of a list, and Tab leaves it.
def active_descendant(session: Session) -> None:
    items = ("Naranjo", "Olivo", "Sauce", "Mapa del estuario, imagen", "Salir del recorrido")
    steps = ("descendant-1", "descendant-2", "descendant-3", "image", "exit-button")
    answers_in_steps(session, {step: (item,) for step, item in zip(steps, items, strict=True)})
    hidden = [text for text in session.texts() if "Adorno oculto" in text]
    require(not hidden, f"a hidden object was said: {hidden}")
    closes(session)


# Two lines change many times at once, and each arrow reads what its line says at the end.
def chromium_burst(session: Session) -> None:
    expect(session, "line-before", "Old route")
    expect(session, "route", "Forest route")
    expect(session, "stop", "Lake station")
    expect(session, "focus", "Confirm trip, botón")


# Each change of a region is said when it comes, and each key of the history has its own answer.
def live_regions(session: Session) -> None:
    replaced, added = "Este reemplazo no se añade.", "Llegó una ficha nueva."
    expected = {
        "polite": ("Entrega confirmada.",),
        "duplicate": ("Pago recibido.",),
        "urgent": ("Atención inmediata.",),
        "atomic": ("Saldo disponible: cinco pesos",),
        "off": (),
        "replacement": ("Ficha pendiente.",),
        "removal": (replaced,),
        "addition": (added,),
        "notice": ("Aviso explícito del documento.",),
        "last": (added,),
        "previous": (replaced,),
        "next": (added,),
    }
    for step, phrases in expected.items():
        said = tuple(session.answers(step))
        require(said == phrases, f"{step}: {said}")


# Each kind of change of a text has its name and its role.
def web_edit(session: Session) -> None:
    answers_in_steps(
        session,
        {
            "suggestion": ("sugerencia del itinerario, sugerencia",),
            "insertion": ("agregado el tren expreso, texto insertado",),
            "deletion": ("suprimido el viaje nocturno, texto eliminado",),
            "end": ("fin de los cambios",),
        },
    )
    closes(session)


# What a page says of its controls comes with each one, and the details when they are asked.
def web_metadata(session: Session) -> None:
    mistake = "el código debe tener seis letras"
    answers_in_steps(
        session,
        {
            "current": (
                "viaje vigente",
                "página actual",
                "descripción del rol ruta del mes",
                "atajo alt+t",
            ),
            "popup": ("abrir ayuda", "abre diálogo"),
            "invalid": ("código de reserva", "inválid", mistake),
            "details": ("condiciones del viaje",),
            "where-am-i": ("condiciones del viaje", "el pasaje permite un cambio gratuito"),
        },
    )
    closes(session)


# The help of an entry is said once, and each row with its own arrow.
def popup(session: Session) -> None:
    helps = [text for text in session.texts() if "Usá el código del recibo" in text]
    require(len(helps) == 1, f"the help was said {len(helps)} times")
    inner = [text for text in session.texts() if "Detalles internos" in text]
    require(not inner, f"a panel that is not a help was said: {inner}")
    answers_in_steps(
        session,
        {
            "show-popup": ("Usá el código del recibo",),
            "describe-entry": ("Código de entrega, texto, editable",),
            "second-row": ("Entrega sur",),
            "third-row": ("Entrega oeste",),
        },
    )
    closes(session)


# Each arrow names the new choice once.
def selection_changed(session: Session) -> None:
    for step, fruit in (("down-1", "Manzana"), ("down-2", "Naranja"), ("up-1", "Manzana")):
        said = [text for text in session.during(step) if text in ("Pera", "Manzana", "Naranja")]
        require(said == [fruit], f"{step}: {said}")


# Enter brings the focus to the place of the link, and the reader reads its line when it is asked.
def fragment_links(session: Session) -> None:
    for name, target in (
        ("river", "River destination"),
        ("harbor", "Harbor destination"),
    ):
        opened = session.during(f"{name}-open")
        arrived = any(target in text and "título" in text for text in opened)
        require(arrived, f"{name}: {opened}")
        require(target in session.during(f"{name}-line"), f"{name}: the line was not read")
    closes(session)


# While the dialog is open nothing of what is behind it is said, and it is there again after Escape.
def modal_review(session: Session) -> None:
    heading = "Dialog heading, título"
    answers_in_steps(
        session,
        {
            "open": ("Close review dialog, botón",),
            "back": (heading,),
            "next": ("No hay otro elemento de ese tipo.",),
            "list": (f"{heading}, 1 de 1",),
            "escape": ("Open review dialog, botón",),
            "list-outside": ("Before the dialog, título, 1 de 2",),
        },
    )
    start, _ = session.span("open")
    end, _ = session.span("escape")
    inside = [phrase.text for phrase in session.phrases if start <= phrase.at < end]
    behind = [text for text in inside if "side the dialog" in text or "fore the dialog" in text]
    require(not behind, f"the page behind the dialog was read: {behind}")
    closes(session)


# The first arrow goes to the browser and the second one is of the reader.
def pass_through(session: Session) -> None:
    line = "La corriente baja despacio."
    told = [text for text in session.texts() if text == "La próxima tecla va a la aplicación."]
    require(len(told) == 1, f"the notice was said {len(told)} times")
    require(told[0] in session.during("pass"), "the notice did not come with its key")
    first = session.during("first-arrow")
    require(line not in first, f"the reader took the first arrow: {first}")
    second = session.during("second-arrow")
    require(line in second, f"the reader did not take the second arrow: {second}")
    answers_in_steps(session, {"report": ("Flechas de la página 1, 0, 0, 0.",)})
    closes(session)


# While the focus mode is on, the arrows are of the page. In navigation each one reads its line.
def web_modes(session: Session) -> None:
    answers_in_steps(
        session,
        {
            "browse-arrow": ("La corriente baja despacio.",),
            "pinned-browse-arrow": ("abxc",),
            "pinned-link-arrow": ("Enlace de la plaza",),
            "report": (
                "Texto abxc. Flechas de la página 0, 1, 1, 1. Editor con abc. Con foco fijado.",
            ),
        },
    )
    for step in ("editor-arrow", "pinned-focus-arrow", "pinned-next-arrow"):
        require(not session.during(step), f"{step}: {session.during(step)}")
    modes = [text for text in session.texts() if text in ("Modo navegación.", "Modo foco.")]
    require(modes == ["Modo navegación.", "Modo foco."], f"the modes were said as {modes}")
    closes(session)


# Whatever the moment in which a button changes its name, the user ends up knowing the last one, and
# hears it once.
def renamed_focus(session: Session) -> None:
    for number in range(1, 13):
        said = "\n".join(session.during(f"button-{number}"))
        times = said.count(f"Entrega {number}")
        require(times == 1, f"button-{number}: its last name was said {times} times: {said!r}")
    closes(session)


# Every selection is said once, with the late movement of the cursor in the middle of the question.
def late_cursor(session: Session) -> None:
    marks = [step for step in session.steps if step.text != "late-cursor"]
    late = [step.at for step in session.steps if step.text == "late-cursor"]
    selections = 0
    for mark, following in pairwise([*marks, None]):
        if not mark.text.startswith("select-"):
            continue
        selections += 1
        end = following.at if following else sys.maxsize
        said = [phrase for phrase in session.phrases if mark.at <= phrase.at < end]
        named = [phrase.at for phrase in said if phrase.text.endswith("Seleccionado, hola mundo")]
        require(len(named) == 1, f"{mark.text}: {[phrase.text for phrase in said]}")
        moved = [at for at in late if mark.at <= at < named[0]]
        require(moved, f"{mark.text}: the cursor did not move before the answer")
    require(selections == 10, f"there were {selections} selections")
    require(session.during("close")[-1:] == [CLOSED], "the reader did not say that it closed")


CHECKS = {
    "active-descendant": active_descendant,
    "chromium-burst": chromium_burst,
    "fragment-links": fragment_links,
    "late-cursor": late_cursor,
    "live-regions": live_regions,
    "modal-review": modal_review,
    "pass-through": pass_through,
    "popup": popup,
    "renamed-focus": renamed_focus,
    "selection-changed": selection_changed,
    "web-edit": web_edit,
    "web-metadata": web_metadata,
    "web-modes": web_modes,
}
