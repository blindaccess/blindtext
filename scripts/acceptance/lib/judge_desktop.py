"""What the reader has to say in the checks of the desktop and of GTK."""

from __future__ import annotations

import os
import re
import sys
from itertools import pairwise
from pathlib import Path

from heard import CLOSED, SECOND, Session, Wrong, expect, require

# Ctrl+T and Ctrl+Tab.
TAB_KEYS = {"ffe3+74", "ffe3+ff09"}
SWITCHED = ("Editor de prueba", "Calculadora de prueba")
# The document of the Writer check, which has a blank paragraph and one of two lines.
LONG_LINE = "La tarde larga " + "sigue despacio por el camino del río " * 4 + "hasta el final."
# The voice of the check that lacks its language on purpose.
HALF_VOICE = "A la voz Half le falta el idioma Nowhere de RHVoice."
WRITER_PARAGRAPHS = ["El primer día.", "Horizonte claro.", "", LONG_LINE, "Última nota."]


# Each Tab names one application while Alt is down, and the two take turns.
def app_switcher(session: Session) -> None:
    named = []
    for step in ("tab-1", "tab-2", "tab-3"):
        found = [text for text in session.during(step) if text in SWITCHED]
        require(len(found) == 1, f"{step}: {found}")
        named += found
    require(named[0] == named[2] != named[1], f"the applications are {named}")


# A claim that is not true says nothing of the panel, and the real focus does, once.
def ancestor_focus(session: Session) -> None:
    panel = "Grupo de edición, panel"
    expect(session, "show-alert", "Guardado sin errores")
    claimed = session.during("parent-claim")
    require(not any(panel in text for text in claimed), f"the panel had no focus: {claimed}")
    described = session.during("describe-focus")
    require(any("Título de la nota" in text for text in described), f"the focus: {described}")
    grabbed = [text for text in session.during("parent-grab") if text.endswith(panel)]
    require(len(grabbed) == 1, f"the panel took the focus: {session.during('parent-grab')}")


# The bar speaks each time that it appears, and not when it goes away.
def information_bar(session: Session) -> None:
    for step, times in (("show", 1), ("hide", 0), ("show-again", 1)):
        said = [text for text in session.during(step) if text.endswith("Cambios guardados")]
        require(len(said) == times, f"{step}: {session.during(step)}")


# Each change of a control, and the dialog at the end of the path.
def states(session: Session) -> None:
    said = session.texts()
    position = 0
    for phrase in ("editable", "Volumen, control deslizante", "vertical", "horizontal"):
        require(phrase in said[position:], f"{phrase!r} is missing after {said[:position]}")
        position = said.index(phrase, position) + 1
    dialog = session.during("modal")
    require(any("Aviso, diálogo, modal" in text for text in dialog), f"the dialog: {dialog}")


# The notice comes while the text is read, and the reading goes on after it.
def notification(session: Session) -> None:
    start, _ = session.span("say-all")
    shown, leaves = session.span("notify")
    first = [phrase for phrase in session.phrases if "El tren sale a las ocho," in phrase.text]
    notices = [phrase for phrase in session.phrases if "Descarga terminada" in phrase.text]
    require(first and start <= first[0].at, "the reading did not begin")
    require(notices and "El archivo está listo" in notices[0].text, f"the notice: {notices}")
    delay = notices[0].at - shown
    require(delay >= 0, "the notice was said before it was sent")
    require(delay < 4 * SECOND, "the notice came late")
    require(any("El regreso tarda cuatro horas." in text for text in session.texts()), "the end")
    # what waits in the queue of a mute device is not being read yet
    before = session.heard(first[0].at, notices[0].at)
    require(before > SECOND // 10, f"only {before / SECOND:.2f} s were heard before the notice")
    # the first line alone takes about eight seconds, and the notice comes at its beginning
    # and what the next steps say is not the reading
    after = session.heard(notices[0].at, min(leaves, notices[0].at + 30 * SECOND))
    require(after > 8 * SECOND, f"only {after / SECOND:.1f} s were heard after the notice")


# Every window is heard whole, with its own title. The silence in the middle does not count.
def windows(session: Session) -> list[str]:
    taps = [step for step in session.steps if step.text.startswith("tap-")]
    require(len(taps) == 6, f"there were {len(taps)} windows")
    titles = []
    for tap in taps:
        end = tap.at + 4 * SECOND
        said = [phrase.text for phrase in session.phrases if tap.at <= phrase.at < end]
        named = [text for text in said if ", ventana. Campo largo de " in text]
        require(named, f"{tap.text}: {said}")
        titles.append(named[-1].partition(",")[0])
        require(f"Campo largo de {titles[-1]}" in named[-1], f"{tap.text}: {named[-1]}")
        sound = session.heard(tap.at, end) / SECOND
        require(sound > 2, f"{tap.text}: only {sound:.2f} s were heard")
        opened = tap.text.removeprefix("tap-")
        require(opened.isdigit() or opened == titles[-1], f"{tap.text} said {titles[-1]}")
    print("windows:", " ".join(titles))
    return titles


# Two windows take turns, and a window alone comes back each time.
def windows_switch(session: Session) -> None:
    titles = windows(session)
    turns = all(before != after for before, after in pairwise(titles))
    require(turns and set(titles) == {"Agenda", "Cartas"}, f"the windows are {titles}")


# The letters of the plain entry are said. In the protected one nothing is, however long it is.
def password_gtk(session: Session) -> None:
    def letters(said: list[str]) -> list[str]:
        return [text.strip() for text in said if len(text.strip()) == 1]

    spelled = letters(session.texts())
    require(spelled == ["x", "y", "z"], f"the letters that were said are {spelled}")
    for letter in "xyz":
        said = letters(session.during(f"plain-{letter}"))
        require(said == [letter], f"the key {letter} said {said}")
    entered = session.during("to-password")
    require(any("Clave, campo de contraseña" in text for text in entered), f"the focus: {entered}")
    for step in ("secret-a", "secret-b", "secret-c", "secret-backspace"):
        require(not session.during(step), f"{step}: {session.during(step)}")
    refuse_secret(session.texts())


# No phrase has the letters of the secret, together nor apart, whatever is between them. Neither do
# several phrases, one letter in each.
def refuse_secret(said: list[str]) -> None:
    words = re.findall(r"[^\W_]+", " ".join(said).lower())
    letters = "".join(word for word in words if len(word) == 1)
    is_spelled = any(part in letters for part in ("ab", "bc"))
    require(not is_spelled, f"the secret was spelled in several phrases: {said}")
    for text in said:
        words = re.findall(r"[^\W_]+", text.lower())
        require(not {"ab", "abc", "bc"} & set(words), f"the secret was said: {text!r}")


# The caret of Writer goes to the next cell with Tab and comes back with Shift+Tab.
def writer_tab(session: Session) -> None:
    for step, cell in (("cell-next", "Horizonte"), ("cell-back", "Puente combinado")):
        said = session.during(step)
        require(any(cell in text for text in said), f"{step}: {said}")


# Each paragraph of Writer is another object, and the arrows read them as one text.
def writer_paragraphs(session: Session) -> None:
    second = "Horizonte claro."
    first_line, wrapped, last_line = writer_lines(session)
    for step, text in (
        ("down-second", second),
        ("down-blank", "en blanco"),
        ("down-long", first_line),
        ("down-wrapped", wrapped),
        ("up-long", first_line),
        ("up-blank", "en blanco"),
        ("up-second", second),
        ("end", "en blanco"),
        ("right-next", "en blanco"),
        ("left-back", "en blanco"),
        ("enter", "en blanco"),
        ("letter", "x"),
        ("backspace", "x"),
        ("join", second),
        ("first", "El primer día."),
        ("last", "Última nota."),
        ("up-again", last_line),
    ):
        said = [phrase.strip() for phrase in session.answers(step)]
        require(said == [text], f"{step}: {text!r} was expected and not {said}")
    # "where am I" says the role and then the line of the cursor
    where = " ".join(session.during("where"))
    require("párrafo" in where.partition("hasta el final.")[0], f"where am I: {where}")
    lines = [phrase.strip() for phrase in session.during("where")]
    require(last_line in lines, f"where am I has no line: {where}")
    selected = session.during("select")
    require("Seleccionado, Última nota." in selected, f"the selection: {selected}")
    # the focus reads the paragraph, unless it was the last thing said and the reader never left it
    asked, _ = session.span("take-focus")
    before = [phrase.text for phrase in session.phrases if phrase.at < asked]
    said = before[-1:] + session.during("take-focus")
    require("El primer día." in said, "the first paragraph was not read")


# The lines of the long paragraph as they were said: together they are the paragraph.
def writer_lines(session: Session) -> list[str]:
    said = [" ".join(session.answers(step)) for step in ("down-long", "down-wrapped", "up-again")]
    first, wrapped, last = (line.split() for line in said)
    words = LONG_LINE.split()
    two_lines = first + wrapped == words and last == wrapped
    three_lines = first + wrapped + last == words
    whole = first and wrapped and last and (two_lines or three_lines)
    require(whole, f"these are not the lines of the paragraph: {said}")
    return [line.strip() for line in said]


# The bus goes away and comes back, and then the reader speaks again.
def lost_bus(session: Session) -> None:
    require("antes" in session.during("ask-antes"), "nothing was said before the cut")
    require("después" in session.during("ask-después"), "nothing was said after the cut")
    # without the bus the desktop gives no keys to the reader, which has to tell it at once
    lost, back = session.span("bus-lost")[0], session.span("bus-back")[0]
    told = [phrase.text for phrase in session.phrases if lost <= phrase.at < back]
    notice = "Los atajos del lector no están disponibles en este escritorio."
    require(notice in told, f"the lack of the keys was not told: {told}")
    used = session.during("use-c")
    require("c" in used and any("Notas" in text for text in used), f"after the cut: {used}")


# Orca comes and goes, and the reader speaks again when it is alone.
def orca_leaves(session: Session) -> None:
    require("a" in session.during("use-a"), f"before Orca: {session.during('use-a')}")
    used = session.during("use-b")
    require("b" in used and any("Notas" in text for text in used), f"after Orca: {used}")


# With an Orca from the beginning there is only one voice, until it leaves. The capture also has
# what the reader would have said, so the sound tells it.
def orca_first(session: Session) -> None:
    start, _ = session.span("use-a")
    left, _ = session.span("orca-left")
    beside = session.heard(start, left)
    require(beside == 0, f"the reader sounded over Orca for {beside / SECOND:.2f} s")
    used = session.during("use-b")
    require("b" in used and any("Notas" in text for text in used), f"after Orca: {used}")
    alone = session.heard(*session.span("use-b"))
    require(alone > SECOND // 2, f"only {alone / SECOND:.2f} s were heard after Orca")


# Each change of tab says the title of the tab that it goes to, while the bar keeps the focus.
def tabs_of_browser(session: Session) -> None:
    # the Chromium of Debian opens its search page in a new tab, and names it when it comes back
    returned = {"New Tab", "DuckDuckGo Private Search Engine"}
    tabs, current = [{"Paseo"}], 0
    for step, following in pairwise([*session.steps, None]):
        if step.text == "ffe3+74":
            tabs.append(returned)
            current, titles = len(tabs) - 1, {"New Tab"}
        elif step.text == "ffe3+ff09":
            current = (current + 1) % len(tabs)
            titles = tabs[current]
        else:
            continue
        end = following.at if following else step.at + 2 * SECOND
        said = [phrase.text for phrase in session.phrases if step.at <= phrase.at < end]
        require(titles.intersection(said), f"{step.text}: {sorted(titles)} is not in {said}")


# Each key of the address bar has its echo, after the bar has said that it has the focus.
def address_bar(session: Session) -> None:
    keys = [step.text for step in session.steps if step.text != "texto-ventana"]
    require(keys, "no key was pressed")
    said = [phrase.text for phrase in session.phrases if phrase.at >= session.span(keys[0])[0]]
    require([text for text in said if text != CLOSED], "the reader said nothing after the keys")
    if keys[0] != "ffe3+6c":
        return
    entered = session.during("ffe3+6c")
    named = ("Search or enter address", "Address and search bar")
    require(any(name in text for name in named for text in entered), f"the bar: {entered}")
    # some letters bring a proposal, so the echo is one of the phrases of its key
    letters = [key for key in keys if len(key) == 2]
    if TAB_KEYS.intersection(keys):
        tabs_of_browser(session)
        return
    require(letters, "no letter was typed")
    echo_of_each_press(session)


# The echo of each press is looked for before the next key, also when the letter repeats.
def echo_of_each_press(session: Session) -> None:
    silent = []
    for step, following in pairwise([*session.steps, None]):
        if len(step.text) != 2:
            continue
        end = following.at if following else sys.maxsize
        letter = "punto" if step.text == "2e" else chr(int(step.text, 16))
        said = [phrase.text for phrase in session.phrases if step.at <= phrase.at < end]
        if letter not in said:
            silent.append(f"{letter}: {said}")
    require(not silent, f"keys without echo: {silent}")


# The keys with a second for them bring each one another program. In a burst only the last answer
# has to come.
def slow_menu(session: Session) -> None:
    keys = [step for step in session.steps if step.text.startswith("key-")]
    require(keys, "no key was pressed")
    answered, spaced, silent = [], 0, []
    for key, following in pairwise([*keys, None]):
        end = following.at if following else sys.maxsize
        said = [phrase.text for phrase in session.phrases if key.at <= phrase.at < end]
        said = [text for text in said if text != CLOSED]
        if end - key.at >= SECOND:
            spaced += 1
            answered += said[-1:]
            silent += [] if said else [key.text]
    changes = 1 + sum(before != after for before, after in pairwise(answered))
    wanted = min(4, spaced)
    require(answered and changes >= wanted, f"the menu answered to {spaced} keys with {answered}")
    require(not silent, f"the menu was silent after {silent}")


# The draft is said once when it is selected, and once more when the key of the selection asks for
# it.
def mail_asked_selection(session: Session) -> None:
    pattern = re.compile(r"Seleccionado, (?:hell?lo )?abc$")
    for step in ("select-draft", "ask-selection"):
        said = session.during(step)
        found = [text for text in said if pattern.search(text)]
        require(len(found) == 1, f"{step}: the selection was not said once: {said}")


# Each arrow says a row, and the first one also enters the list.
def thunar_rows(session: Session) -> None:
    rows = ("alfa", "beta", "nota.txt")

    def named(step: str) -> list[str]:
        said = session.during(step)
        pairs = ((row, text) for text in said for row in rows)
        return [row for row, text in pairs if re.search(rf"(^|\. ){re.escape(row)}, ", text)]

    for step, row in zip(("first", "second", "third", "close"), (*rows, None), strict=True):
        found = list(dict.fromkeys(named(step)))
        require(found == ([row] if row else []), f"{step}: {session.during(step)}")


# Each turn says its selection and then how much leaves it: with the letter d and without it.
def mail_selection(session: Session) -> None:
    # any other text or count is a wrong turn too
    pattern = re.compile(r"(Seleccionado, \S+|[\d.,]+ caracteres fuera de la selección)$")
    said = [found[1] for text in session.texts() if (found := pattern.search(text))]
    turns = [
        "Seleccionado, abcd",
        "4 caracteres fuera de la selección",
        "Seleccionado, abc",
        "3 caracteres fuera de la selección",
    ] * 20
    wrong = next((place for place, pair in enumerate(zip(said, turns)) if pair[0] != pair[1]), None)
    require(said == turns, f"{len(said)} of {len(turns)} phrases, the first wrong one is {wrong}")


# Each value is said in its own step while the slider has the focus, and the last one is not.
def value_slider(session: Session) -> None:
    marks = [(step.at, step.text.partition(" ")[0]) for step in session.steps]
    names = [name for _, name in marks]
    # the application writes its step just after the change, so the voice may be a little before
    early = SECOND // 2

    # how many times a value is said in a step
    def times(step: str, value: str) -> int:
        place = names.index(step)
        start = marks[place][0] - early
        end = marks[place + 1][0] - early if place + 1 < len(marks) else sys.maxsize
        pattern = rf"(?<!\d){value.replace('.', '[.,]')}(?!\d)"
        said = [phrase.text for phrase in session.phrases if start <= phrase.at < end]
        return sum(bool(re.search(pattern, text)) for text in said)

    for value in ("12.75", "37.5", "81.25"):
        require(f"valor-{value}" in names, f"the step valor-{value} never came")
        count = times(f"valor-{value}", value)
        require(count == 1, f"{value} was said {count} times")
    # the application may write the same value again, which is no news
    if "repite-37.5" in names:
        require(times("repite-37.5", "37.5") == 0, "a value that did not change was said again")
    require("pierde-foco" in names, "the step pierde-foco never came")
    lost = marks[names.index("pierde-foco")][0] - early
    after = [phrase.text for phrase in session.phrases if phrase.at >= lost]
    # a point or a comma is part of the number only between two digits
    unfocused = r"(?<!\d)(?<!\d[.,])25(?!\d|[.,]\d)"
    heard = [text for text in after if re.search(unfocused, text)]
    require(not heard, f"the value of a control without focus was said: {heard}")


# Each press says its lock and nothing says one before the first press.
def lock_keys(session: Session) -> None:
    before = [phrase.text for phrase in session.phrases if phrase.at < session.steps[0].at]
    require(not any(text.startswith("Bloq") for text in before), f"before the keys: {before}")
    for step, state in (
        ("caps-on", "Bloq Mayús activado."),
        ("caps-off", "Bloq Mayús desactivado."),
        ("num-on", "Bloq Num activado."),
        ("num-off", "Bloq Num desactivado."),
    ):
        said = [text for text in session.answers(step) if text.startswith("Bloq")]
        require(said == [state], f"{step}: {said}")
    require(session.during("close")[-1:] == [CLOSED], "the reader did not say that it closed")


# The voices of the folder by the names that they have to be said with, one in each line of a file.
def voices_of_folder() -> set[str]:
    path = os.environ.get("VOICE_INVENTORY")
    require(path, "nobody told which voices are in the folder")
    return set(Path(str(path)).read_text(encoding="utf-8").splitlines())


# Each press says another voice, and only the one that is half there says its lack. The last press
# goes round to the first one.
def go_round(session: Session, folder: set[str]) -> None:
    presses = [step.text for step in session.steps if step.text.startswith("press-")]
    require(presses, "no key was pressed")
    about = re.compile(r"(Voz .+\.|A la voz .+ le falta .+\.)$")
    answers = []
    for press in presses:
        said = [text for text in session.answers(press) if about.match(text)]
        require(len(said) == 1, f"{press}: {session.answers(press)}")
        answers += said
    *turn, again = answers
    require(turn and again == turn[0], f"the last press is not the first voice: {answers}")
    require(len(set(turn)) == len(turn), f"a voice came twice: {answers}")
    lacks = [text for text in turn if "le falta" in text]
    require(lacks == [HALF_VOICE], f"these voices are not whole: {lacks}")
    require("Voz eSpeak." in turn, f"eSpeak did not come back: {answers}")
    expected = {f"Voz {name}." for name in folder} | {"Voz eSpeak.", HALF_VOICE}
    require(set(turn) == expected, f"these voices are not the ones: {set(turn) ^ expected}")
    require(session.during("close")[-1:] == [CLOSED], "the reader did not say that it closed")


# With real voices, every one of the folder comes.
def voice_key(session: Session) -> None:
    go_round(session, voices_of_folder())


# The only voice of the folder lacks its language, and eSpeak goes on speaking.
def voice_key_alone(session: Session) -> None:
    lack = HALF_VOICE
    for press, answer in (("press-0", lack), ("press-1", "Voz eSpeak."), ("press-2", lack)):
        expect(session, press, answer)
    go_round(session, set())


CHECKS = {
    "writer-paragraphs": writer_paragraphs,
    "address-bar": address_bar,
    "ancestor-focus": ancestor_focus,
    "app-switcher": app_switcher,
    "information-bar": information_bar,
    "lock-keys": lock_keys,
    "lost-bus": lost_bus,
    "mail-asked-selection": mail_asked_selection,
    "mail-selection": mail_selection,
    "notification": notification,
    "orca-first": orca_first,
    "orca-leaves": orca_leaves,
    "password-gtk": password_gtk,
    "slow-menu": slow_menu,
    "states": states,
    "value-slider": value_slider,
    "thunar-rows": thunar_rows,
    "voice-key": voice_key,
    "voice-key-alone": voice_key_alone,
    "windows-open": windows,
    "windows-single": windows,
    "windows-switch": windows_switch,
    "writer-tab": writer_tab,
}
__all__ = ["CHECKS", "Wrong", "refuse_secret"]
