"""What the reader has to say in the checks of pages and long readings."""

from __future__ import annotations

import itertools
import re
import sys

from heard import CLOSED, SECOND, Session, expect, require
from judge_desktop import refuse_secret

ORDINALS = ["primer", "segundo", "tercer", "cuarto", "quinto", "sexto"]
# The numbers from one to sixty as the voice writes them.
UNITS = ["uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve"]
LOW_NUMBERS = [
    *UNITS,
    *re.findall(r"\w+", "diez once doce trece catorce quince dieciséis diecisiete"),
    *re.findall(r"\w+", "dieciocho diecinueve veinte veintiuno veintidós veintitrés"),
    *re.findall(r"\w+", "veinticuatro veinticinco veintiséis veintisiete veintiocho veintinueve"),
]
NUMBERS_TO_SIXTY = [
    *LOW_NUMBERS,
    *(
        ten + unit
        for ten in ("treinta", "cuarenta", "cincuenta")
        for unit in ("", *(f" y {name}" for name in UNITS))
    ),
    "sesenta",
]


# Each change of the page is said in its own time, and the ordinary text is not.
def alerts(session: Session, browser: str) -> None:
    require("Texto común" not in " ".join(session.texts()), "an ordinary text was announced")
    expect(session, "inserted", "El código no es correcto.")
    expect(session, "embedded", "Error: falta el correo.")
    expect(session, "ordinary")
    expect(session, "six-texts", *(f"Falta el {name} dato." for name in ORDINALS))
    expect(session, "six-children", *(f"Llegó el {name} mensaje." for name in ORDINALS))
    expect(session, "shown", "La contraseña venció.")
    # Firefox tells nothing of a status that is born with its text
    expect(session, "status", *["Se guardó el borrador."] * (browser == "chromium"))
    around = " ".join(session.answers("around"))
    require(around == "Quedan tres lugares libres.", f"the words around the link: {around!r}")


# A page is read from its first line to the last one, in order and without repeating any.
def page_reading(session: Session) -> None:
    # the page was already read once before it is loaded again
    said = session.during("reload")
    loads = [place for place, text in enumerate(said) if "Documento cargado" in text]
    require(loads, f"the page was not loaded again: {said}")
    lines = [text for text in said[loads[-1] :] if text.startswith("Renglón ")]
    expected = [f"Renglón {name}." for name in NUMBERS_TO_SIXTY]
    pairs = enumerate(zip(lines, expected))
    wrong = next((pair for pair in pairs if pair[1][0] != pair[1][1]), None)
    require(lines == expected, f"{len(lines)} lines were read, the first wrong one is {wrong}")


# The note of check-pause.sh.
NOTE = (
    "La primera oracion de la nota es bastante larga para que se pueda cortar por la mitad "
    "mientras suena. La segunda oracion viene despues y tambien es larga, asi se nota si se salta "
    "algo. La tercera termina."
)


# Control silences the voice at once, and the next Control goes on to the end.
def pause(session: Session) -> None:
    controls = [step for step in session.steps if step.text == "ffe3"]
    require(len(controls) == 2, f"there were {len(controls)} presses of Control")
    first, second = (step.at for step in controls)
    require(session.heard(first - SECOND, first) > 0, "nothing sounded before Control")
    silence = session.heard(first + SECOND // 2, second)
    require(silence == 0, f"{silence / SECOND:.2f} s were heard while the voice was silenced")
    require(session.heard(second, second + 5 * SECOND) > SECOND, "nothing sounded after the second")
    # the voice was in the first sentence, so what is left of it and the other two come in order
    after = [phrase.text for phrase in session.phrases if phrase.at >= second]
    left = " ".join(" ".join(text for text in after if text != CLOSED).split())
    begins_in_time = len(left) > len(NOTE.partition(". ")[2])
    require(begins_in_time and NOTE.endswith(left), f"the rest was not read: {after}")
    sound = session.heard(second, sys.maxsize)
    require(sound > 5 * SECOND, f"the rest only sounded for {sound / SECOND:.2f} s")


# The part that each key of the long sentence asks for. The last sentence comes after the three.
LONG_JUMPS = {
    "read": 0,
    "next-1": 1,
    "next-2": 2,
    "next-3": 3,
    "back-1": 2,
    "back-2": 1,
    "back-3": 0,
    "again-1": 1,
    "again-2": 2,
    "again-3": 3,
}


# The parts of a sentence that does not fit follow each other, forward and back.
def long_sentence(session: Session) -> None:
    numbers = [numbers_of(text) for text in session.texts() if "dato" in text]
    for found in numbers:
        require(found == list(range(found[0], found[-1] + 1)), f"a part jumps after {found[0]}")
    whole = sorted({(found[0], found[-1]) for found in numbers})
    require(len(whole) == 3, f"the sentence has other parts: {whole}")
    require(whole[0][0] == 1 and whole[-1][1] == 1100, f"the ends are {whole}")
    joined = all(before[1] + 1 == after[0] for before, after in itertools.pairwise(whole))
    require(joined, f"the parts do not follow each other: {whole}")
    for step, target in LONG_JUMPS.items():
        said = session.during(step)
        places = [
            whole.index((found[0], found[-1])) if (found := numbers_of(text)) else len(whole)
            for text in said
            if numbers_of(text) or text == "Última oración."
        ]
        # what follows each part is asked for in advance
        ahead = [target, target + 1] if target < len(whole) else [target]
        require(places in ([target], ahead), f"{step}: the parts were read as {places}")
    require(session.during("read")[0].strip() == "Primera oración.", "the beginning was not read")
    expect(session, "again-4", "No hay más texto.")


def numbers_of(text: str) -> list[int]:
    return [int(number) for number in re.findall(r"dato(\d+)", text)]


# A window interrupts the reading, says its name, and the reading goes on to the end.
def notice_in_reading(session: Session) -> None:
    said = session.texts()
    notice = [place for place, text in enumerate(said) if "Aviso del programa" in text]
    require(len(notice) == 1, f"the window was said {len(notice)} times")
    names = ["uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "diez"]
    places = [
        [place for place, text in enumerate(said) if f"número {name}," in text] for name in names
    ]
    require(all(places), f"some sentence was not read: {said}")
    require(places[0][0] < notice[0] < places[-1][-1], f"the window did not interrupt: {said}")
    last = [found[-1] for found in places]
    require(last == sorted(last), f"the sentences are not in order: {said}")


# The lines of the frame come once each, between what surrounds it, in the order of the voice.
def web_frame(session: Session) -> None:
    expected = [
        "Before the embedded document.",
        "Entrada a marco, River forecast.",
        "The river rises on Tuesday.",
        "The harbor reopens on Friday.",
        "Salida de marco, River forecast.",
        "After the embedded document.",
    ]
    spoken = "\n".join(session.texts())
    pattern = "|".join(map(re.escape, expected))
    require(re.findall(pattern, spoken) == expected, f"the frame was read as {spoken!r}")
    # each key moves one line, and the entrance and the exit go with the line that they are beside
    for number, lines in enumerate((expected[:1], expected[1:3], expected[3:4], expected[4:])):
        said = re.findall(pattern, "\n".join(session.during(f"frame-line-{number}")))
        require(said == lines, f"the key {number} read {said}")
    require(spoken.count("River forecast") == 2, "the name of the frame was repeated")
    require(session.texts()[-1] == CLOSED, "the reader did not close")


# The option is said when it takes the focus, with its place, although the page was already read.
def web_context(session: Session) -> None:
    said = "\n".join(session.answers("virtual-option"))
    require("Valle virtual" in said, f"the option was not said with its focus: {said!r}")
    place = "veintitrés de noventa" in said or "23 de 90" in said
    require(place, f"the place of the option was not said with its focus: {said!r}")


# Each key of a category goes to its element, and each arrow of the list to its place in it.
def web_categories(session: Session) -> None:
    for category, first, second, before in (
        ("heading", "First heading, título", "Second heading, título", ()),
        ("link", "First link, enlace", "Second link, enlace", ()),
        (
            "form",
            "First field, campo de texto",
            "Second field, campo de texto",
            ("Start category review, botón",),
        ),
        ("table", "First timetable, tabla", "Second timetable, tabla", ()),
    ):
        listed = [*before, first, second]
        places = [f"{name}, {place} de {len(listed)}" for place, name in enumerate(listed, 1)]
        expected = {
            "next-1": first,
            "next-2": second,
            "previous": first,
            "list": places[0],
            **{f"down-{place}": text for place, text in enumerate(places[1:], 1)},
            "close": "Lista del documento cerrada.",
        }
        for step, phrase in expected.items():
            said = session.answers(f"{category}-{step}")
            require(said == [phrase], f"{category}-{step}: {said}")
    require(session.texts()[-1] == CLOSED, "the reader did not close")


# The page tells that it was written in the protected field, and the reader says nothing of it.
def password_web(session: Session) -> None:
    require("x" in session.during("before"), f"the plain echo: {session.during('before')}")
    entered = session.during("enter")
    protected = [text for text in entered if "Access code" in text and "contraseña" in text]
    require(protected, f"the protected field: {entered}")
    for step in ("secret-a", "secret-b", "secret-c", "secret-backspace"):
        require(not session.during(step), f"{step}: {session.during(step)}")
    left = session.during("leave")
    require(any("Complete" in text for text in left), f"the page did not get the keys: {left}")
    require("z" in session.during("after"), f"the plain echo: {session.during('after')}")
    refuse_secret(session.texts())
    require(session.texts()[-1] == CLOSED, "the reader did not close")


CHECKS = {
    "alerts-chromium": lambda session: alerts(session, "chromium"),
    "alerts-firefox": lambda session: alerts(session, "firefox"),
    "long-sentence": long_sentence,
    "notice-in-reading": notice_in_reading,
    "page-reading": page_reading,
    "password-web": password_web,
    "pause": pause,
    "web-categories": web_categories,
    "web-context": web_context,
    "web-frame": web_frame,
}
