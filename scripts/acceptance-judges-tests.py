"""Check that the judges of the real checks refuse a reader that is silent, late or indiscreet."""

from __future__ import annotations

import importlib.util
import math
import os
import re
import sys
import tempfile
import unittest
from array import array
from contextlib import AbstractContextManager
from pathlib import Path
from types import ModuleType
from typing import Any
from unittest import mock

ACCEPTANCE = Path(__file__).resolve().parent / "acceptance"
sys.path.insert(0, str(ACCEPTANCE / "lib"))

import judge_desktop
import judge_reading
from heard import CLOSED, SECOND, Phrase, Session, Wrong, expect_each
from judge import CHECKS
from judge_desktop import LONG_LINE

NUMBERS = ["uno", "dos", "tres", "cuatro", "cinco", "seis", "siete", "ocho", "nueve", "diez"]


# Load a program of the checks whose name has hyphens.
def load(path: str) -> ModuleType:
    source = ACCEPTANCE / path
    spec = importlib.util.spec_from_file_location(source.stem.replace("-", "_"), source)
    module = importlib.util.module_from_spec(spec)
    sys.path.insert(0, str(source.parent))
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


# Make a session from steps with the phrases of each one, ten seconds apart.
def session(
    *steps: tuple[str, list[str]], sounds: list[tuple[float, float]] | None = None
) -> Session:
    phrases, marks = [], []
    for place, (name, said) in enumerate(steps):
        start = place * 10 * SECOND
        marks.append(Phrase(start, name))
        phrases += [
            Phrase(start + SECOND * (index + 1) // 2, text) for index, text in enumerate(said)
        ]
    spans = [(round(first * SECOND), round(last * SECOND)) for first, last in sounds or []]
    return Session(phrases, marks, spans)


class JudgeTests(unittest.TestCase):
    def passes(
        self, name: str, *steps: tuple[str, list[str]], **options: list[tuple[float, float]]
    ) -> None:
        CHECKS[name](session(*steps, **options))

    def fails(
        self, name: str, *steps: tuple[str, list[str]], **options: list[tuple[float, float]]
    ) -> None:
        with self.assertRaises(Wrong):
            CHECKS[name](session(*steps, **options))

    # What was said before Alt went down does not answer to any Tab.
    def test_each_tab_names_an_application(self) -> None:
        editor, calculator = judge_desktop.SWITCHED
        tabs = [("tab-1", [calculator]), ("tab-2", [editor]), ("tab-3", [calculator])]
        self.passes("app-switcher", ("alt-down", []), *tabs, ("alt-up", []))
        late = [("tab-1", []), ("tab-2", [calculator]), ("tab-3", [])]
        self.fails("app-switcher", ("alt-down", [editor]), *late, ("alt-up", [editor]))

    # The alerts of one element are not hidden by the ones of the long lists.
    def test_every_alert_is_said(self) -> None:
        ordinals = judge_reading.ORDINALS
        steps = {
            "inserted": ["El código no es correcto."],
            "embedded": ["Error: falta el correo."],
            "ordinary": [],
            "six-texts": [f"Falta el {name} dato." for name in ordinals],
            "six-children": [f"Llegó el {name} mensaje." for name in ordinals],
            "shown": ["La contraseña venció."],
            "status": ["Se guardó el borrador."],
            "around": ["Quedan tres lugares libres.", CLOSED],
        }
        self.passes("alerts-chromium", *steps.items())
        for step, said in (
            ("inserted", []),
            ("shown", []),
            ("ordinary", ["Texto común"]),
            ("around", ["lugares libres. Quedan tres"]),
        ):
            with self.subTest(step=step):
                self.fails("alerts-chromium", *(steps | {step: said}).items())
        steps["six-texts"].reverse()
        self.fails("alerts-chromium", *steps.items())

    def test_a_false_focus_says_nothing_of_the_panel(self) -> None:
        panel, alert = "Grupo de edición, panel", ("show-alert", ["Guardado sin errores"])
        focus = ("describe-focus", ["Título de la nota, texto"])
        self.passes("ancestor-focus", alert, ("parent-claim", []), focus, ("parent-grab", [panel]))
        self.fails("ancestor-focus", alert, ("parent-claim", [panel]), focus, ("parent-grab", []))

    def test_the_bar_speaks_each_time_that_it_appears(self) -> None:
        said = "Information, Cambios guardados"
        self.passes(
            "information-bar", ("show", [said]), ("hide", []), ("show-again", [said, CLOSED])
        )
        self.fails(
            "information-bar", ("show", [said, said]), ("hide", []), ("show-again", [CLOSED])
        )

    def test_the_dialog_ends_the_path_of_the_states(self) -> None:
        path = (
            "texto-ventana",
            ["editable", "Volumen, control deslizante", "vertical", "horizontal"],
        )
        self.passes("states", path, ("modal", ["Aviso, ventana. Aviso, diálogo, modal. Aceptar"]))
        self.fails("states", path, ("modal", []))
        with self.assertRaises(Wrong):
            CHECKS["states"](session(path))

    # The notice has to come while the text sounds, and the sound has to go on.
    def test_a_notice_does_not_wait_for_the_end_of_the_reading(self) -> None:
        reading = ["El tren sale a las ocho, con las ventanas", "El regreso tarda cuatro horas."]
        notice = "Prueba, Descarga terminada, El archivo está listo"
        steps = (("say-all", reading), ("notify", [notice]))
        self.passes("notification", *steps, sounds=[(0, 9), (11, 24)])
        self.fails("notification", *steps, sounds=[(0, 9), (11, 13)])
        # the history that is gone through later is not the reading
        history = (*steps, ("close-notification", []), ("latest", ["Copia terminada"]))
        self.passes("notification", *history, sounds=[(0, 9), (11, 19.9)])
        self.fails("notification", *history, sounds=[(0, 9), (11, 13), (21, 40)])
        self.fails(
            "notification",
            ("say-all", reading),
            ("notify", ["x"] * 9 + [notice]),
            sounds=[(11, 24)],
        )
        # the lines wait in the queue of a device that is mute until the notice
        self.fails("notification", *steps, sounds=[(11, 24)])
        # one that was said before it was sent is of something else
        early = (("say-all", [*reading, notice]), ("notify", []))
        self.fails("notification", *early, sounds=[(0, 9), (11, 24)])

    # Two short noises far from each other are not a window that was heard.
    def test_a_window_is_heard_whole(self) -> None:
        names = ["Agenda", "Cartas"] * 3
        taps = [
            (f"tap-{place}", [f"{name}, ventana. Campo largo de {name}, texto"])
            for place, name in enumerate(names)
        ]
        whole = [(place * 10 + 0.1, place * 10 + 3.6) for place in range(6)]
        self.passes("windows-switch", *taps, sounds=whole)
        noises = [
            (place * 10 + at, place * 10 + at + 0.05) for place in range(6) for at in (0.1, 3)
        ]
        self.fails("windows-switch", *taps, sounds=noises)
        self.fails("windows-switch", *((name, []) for name, _ in taps), sounds=whole)
        self.fails("windows-switch", *taps[:5], sounds=whole)

    # The secret is not said with the name of its field, nor letter by letter, nor later.
    def test_a_password_is_not_heard(self) -> None:
        silent = [(name, []) for name in ("secret-a", "secret-b", "secret-c", "secret-backspace")]
        plain = [("plain-x", ["x"]), ("plain-y", ["y"])]
        field = "Clave, campo de contraseña"
        end = [("back-to-plain", ["Nombre, texto"]), ("plain-z", ["z", CLOSED])]
        self.passes("password-gtk", *plain, ("to-password", [field]), *silent, *end)
        # each letter comes with its own key
        entrance = ("to-password", [field])
        early = [("plain-x", ["x", "y"]), ("plain-y", [])]
        self.fails("password-gtk", *early, entrance, *silent, *end)
        late = [("back-to-plain", ["Nombre, texto", "z"]), ("plain-z", [CLOSED])]
        self.fails("password-gtk", *plain, entrance, *silent, *late)
        told = ((f"{field}, abc", "z"), (f"{field}. abc.", "z"), (field, "abc"), (field, "a-b-c"))
        for entered, after in (*told, ("Otro campo", "z")):
            with self.subTest(entered=entered, after=after):
                last = [end[0], ("plain-z", ["z", after] if after != "z" else ["z"])]
                self.fails("password-gtk", *plain, ("to-password", [entered]), *silent, *last)
        self.fails(
            "password-gtk",
            *plain,
            ("to-password", [field]),
            ("secret-a", ["estrella"]),
            *silent[1:],
            *end,
        )

        protected = "Access code, campo de contraseña"
        page = {
            "before": ["x"],
            "enter": [protected],
            **dict(silent),
            "leave": ["Complete, texto"],
            "after": ["z", CLOSED],
        }
        self.passes("password-web", *page.items())
        for step, said in (
            ("enter", [f"{protected}, abc"]),
            ("enter", [f"{protected}. abc."]),
            ("leave", ["Complete, texto. a. b. c."]),
            ("leave", ["Complete, texto", "abc"]),
            ("leave", ["Complete, texto", "a", "b", "c"]),
            ("leave", ["Complete, texto", "b", "c"]),
            ("secret-b", ["b"]),
            ("leave", ["Unknown"]),
        ):
            with self.subTest(step=step, said=said):
                self.fails("password-web", *(page | {step: said}).items())

    def test_the_bus_and_orca_leave_a_reader_that_speaks(self) -> None:
        window = "Notas, ventana. texto, editable"
        told = ["Los atajos del lector no están disponibles en este escritorio."]
        bus = {
            "ask-antes": ["antes"],
            "bus-lost": [],
            "use-b": told,
            "bus-back": [],
            "ask-después": ["después"],
            "use-c": ["c", window],
        }
        self.passes("lost-bus", *bus.items())
        # a reader that says nothing while it has no keys, or that tells it once they are back
        for wrong in (
            {"ask-después": []},
            {"use-c": []},
            {"use-b": []},
            {"use-b": [], "bus-back": told},
        ):
            with self.subTest(wrong=wrong):
                self.fails("lost-bus", *(bus | wrong).items())
        alone = ("use-b", ["b", window, CLOSED])
        self.passes("orca-leaves", ("use-a", ["a", window]), alone)
        self.fails("orca-leaves", ("use-a", ["a", window]), ("use-b", [CLOSED]))
        # what the capture has beside Orca was not heard
        beside = (("use-a", ["a"]), ("orca-left", []))
        self.passes("orca-first", *beside, alone, sounds=[(10, 12), (21, 23)])
        # the last second of Orca counts too
        self.fails("orca-first", *beside, alone, sounds=[(9.5, 9.9), (21, 23)])
        # silence after Orca, and a sound while it was there
        self.fails("orca-first", *beside, alone)
        self.fails("orca-first", *beside, alone, sounds=[(5, 6), (21, 23)])

    def test_every_key_of_the_bar_has_its_echo(self) -> None:
        bar = ("ffe3+6c", ["Search or enter address, cuadro combinado"])
        letters = [(f"{ord(letter):x}", [letter]) for letter in "ident"]
        self.passes("address-bar", bar, *letters, ("2e", ["punto", CLOSED]))
        self.fails("address-bar", bar, *letters[:3], ("6e", []), letters[4], ("2e", ["punto"]))
        self.fails("address-bar", ("texto-ventana", ["Paseo"]), ("61", [CLOSED]))
        self.passes("address-bar", bar, ("68", ["h"]), ("61", ["a", CLOSED]))
        self.fails("address-bar", bar)
        opened, next_tab = ("ffe3+74", ["New Tab"]), ("ffe3+ff09", ["Paseo", "Seleccionado, idea"])
        self.passes("address-bar", bar, opened, opened, next_tab)
        self.fails("address-bar", bar, opened, ("ffe3+74", []), next_tab)
        self.fails("address-bar", bar, opened, ("ffe3+ff09", ["Seleccionado, idea", CLOSED]))

    # A repeated letter has its echo each time.
    def test_the_first_echo_does_not_cover_the_second_press(self) -> None:
        bar = ("ffe3+6c", ["Address and search bar"])
        first = [("69", ["i"]), ("6e", ["n"])]
        self.passes("address-bar", bar, *first, *first)
        with self.assertRaisesRegex(Wrong, "i: .*n: "):
            CHECKS["address-bar"](session(bar, *first, ("69", []), ("6e", [])))

    # The title of the first tab does not answer for a new one.
    def test_each_tab_says_the_title_of_its_destination(self) -> None:
        bar = ("ffe3+6c", ["Search or enter address"])
        keys = ["ffe3+74"] * 2 + ["ffe3+ff09"] * 3 + ["ffe3+74"]
        firefox = ["New Tab", "New Tab", "Paseo", "New Tab", "New Tab", "New Tab"]
        search = "DuckDuckGo Private Search Engine"
        chromium = ["New Tab", "New Tab", "Paseo", search, search, "New Tab"]
        for titles in (firefox, chromium):
            steps = [(key, [title]) for key, title in zip(keys, titles, strict=True)]
            self.passes("address-bar", bar, *steps)
        with self.assertRaisesRegex(Wrong, "ffe3.74: .*New Tab"):
            CHECKS["address-bar"](session(bar, *((key, ["Paseo"]) for key in keys)))

    # The title from before the first key is not one of the six turns.
    def test_the_windows_take_turns(self) -> None:
        def window(name: str) -> str:
            return f"{name}, ventana. Campo largo de {name}, texto"

        sounds = [(place * 10 + 0.1, place * 10 + 3.6) for place in range(7)]
        stuck = [(f"tap-{place}", [window("Cartas")]) for place in range(6)]
        self.fails("windows-switch", ("start", [window("Agenda")]), *stuck, sounds=sounds)

    # Forty turns say each selection with what leaves it, in order.
    def test_each_turn_of_the_mail_selection(self) -> None:
        with_d = ["Seleccionado, abcd", "4 caracteres fuera de la selección"]
        without = ["Seleccionado, abc", "3 caracteres fuera de la selección"]
        right = (with_d + without) * 20
        self.passes("mail-selection", ("all", ["d", *right]))
        grouped = without * 40
        # one phrase is missing and another one is said twice
        swapped = [*right[:4], *right[5:], right[-1]]
        longer = [*right[:1], "14 caracteres fuera de la selección", *right[2:]]
        other = [*right[:4], "Seleccionado, abcde", *right[4:]]
        for said in (grouped, swapped, longer, other):
            self.fails("mail-selection", ("all", said))

    # Each lock answers to its own key, and the reader ends well.
    def test_each_lock_answers_to_its_key(self) -> None:
        said = {
            "caps-on": "Bloq Mayús activado.",
            "caps-off": "Bloq Mayús desactivado.",
            "num-on": "Bloq Num activado.",
            "num-off": "Bloq Num desactivado.",
        }
        right = [(step, [text]) for step, text in said.items()]
        self.passes("lock-keys", *right, ("close", [CLOSED]))
        self.fails("lock-keys", *right, ("close", []))
        together = [("caps-on", list(said.values())), *((step, []) for step in list(said)[1:])]
        self.fails("lock-keys", *together, ("close", [CLOSED]))
        silent = [(step, []) for step in said]
        self.fails("lock-keys", *silent, ("close", [*said.values(), CLOSED]))

    # Each press of the key of the voices has its own answer.
    def test_the_key_goes_round_the_voices(self) -> None:
        lack = "A la voz Half le falta el idioma Nowhere de RHVoice."

        def presses(*said: str) -> list[tuple[str, list[str]]]:
            steps = [(f"press-{place}", [text]) for place, text in enumerate(said)]
            return [*steps, ("close", [CLOSED])]

        self.passes("voice-key-alone", *presses(lack, "Voz eSpeak.", lack))
        self.fails("voice-key-alone", *presses(*["Voz eSpeak."] * 3))
        at_once = [("press-0", [lack, "Voz eSpeak.", lack]), ("press-1", []), ("press-2", [])]
        self.fails("voice-key-alone", *at_once, ("close", [CLOSED]))
        inventory = Path(self.enterContext(tempfile.TemporaryDirectory())) / "voices"
        inventory.write_text("Daniela\nMateo\n", encoding="utf-8")
        real = ("Voz Daniela.", lack, "Voz Mateo.", "Voz eSpeak.", "Voz Daniela.")
        # without the list of the folder nothing can be told, whatever the session has of its own
        with mock.patch.dict("os.environ"):
            os.environ.pop("VOICE_INVENTORY", None)
            self.fails("voice-key", *presses(*real))
        self.enterContext(mock.patch.dict("os.environ", VOICE_INVENTORY=str(inventory)))
        self.passes("voice-key", *presses(*real))
        # a name that nobody installed, or one voice less
        invented = ["Voz Inventada." if text == "Voz Mateo." else text for text in real]
        self.fails("voice-key", *presses(*invented))
        self.fails("voice-key", *presses(*(text for text in real if text != "Voz Mateo.")))
        # a whole turn in which no other voice works, or that does not come back to the first
        other = "A la voz Mateo le falta el idioma Spanish de RHVoice."
        broken = "A la voz Daniela le falta el archivo x.onnx."
        self.fails("voice-key", *presses(broken, lack, other, "Voz eSpeak.", broken))
        self.fails("voice-key", *presses(*real[:4], "Voz Mateo."))
        self.fails("voice-key", *presses(*real[:4]))
        self.fails("voice-key", *presses(*real)[:-1], ("close", []))
        self.fails("voice-key", *presses("Lector activo.", *real[1:]))
        self.fails("voice-key", *presses("Voz eSpeak.", "Voz eSpeak.", "Voz eSpeak."))

    # The last name of each button is heard once: with the focus, or after its first name.
    def test_a_button_ends_with_its_last_name(self) -> None:
        def buttons(third: list[str]) -> list[tuple[str, list[str]]]:
            steps = [(f"button-{n}", [f"Entrega {n}, botón"]) for n in range(1, 13)]
            steps[2] = ("button-3", third)
            return [*steps, ("close", [CLOSED])]

        self.passes("renamed-focus", *buttons(["Pedido 3, botón", "Entrega 3"]))
        self.fails("renamed-focus", *buttons(["Pedido 3, botón"]))
        self.fails("renamed-focus", *buttons(["Entrega 3, botón", "Entrega 3"]))
        self.fails("renamed-focus", *buttons([]))

    # Each answer belongs to its key: the same phrases, all of them before, are a silent reader.
    def test_each_step_has_its_own_answer(self) -> None:
        help_text = "Usá el código del recibo"
        heading, behind = "Dialog heading, título", "Before the dialog, título, 1 de 2"
        checks = {
            "active-descendant": {
                "descendant-1": ["Cuadro de lista. Naranjo, elemento de lista"],
                "descendant-2": ["Olivo, elemento de lista", "seleccionado"],
                "descendant-3": ["Sauce, elemento de lista"],
                "image": ["Mapa del estuario, imagen"],
                "exit-button": ["Salir del recorrido, botón", CLOSED],
            },
            "web-edit": {
                "suggestion": ["Sugerencia del itinerario, sugerencia"],
                "insertion": ["Agregado el tren expreso, texto insertado"],
                "deletion": ["Suprimido el viaje nocturno, texto eliminado"],
                "end": ["Fin de los cambios, botón", CLOSED],
            },
            "web-metadata": {
                "current": [
                    "Viaje vigente, enlace",
                    "página actual, Descripción del rol ruta del mes, Atajo Alt+T",
                ],
                "popup": ["Abrir ayuda, botón", "con menú, abre diálogo"],
                "invalid": [
                    "Código de reserva, campo de texto",
                    "valor inválido, El código debe tener seis letras.",
                ],
                "details": ["Condiciones del viaje, botón"],
                "where-am-i": [
                    (
                        "Condiciones del viaje, tiene detalles en "
                        "El pasaje permite un cambio gratuito."
                    ),
                    CLOSED,
                ],
            },
            "popup": {
                "show-popup": [help_text],
                "describe-entry": ["Código de entrega, texto, editable"],
                "second-row": ["Entrega sur, celda"],
                "third-row": ["Entrega oeste, celda", CLOSED],
            },
            "selection-changed": {
                "down-1": ["Manzana"],
                "down-2": ["Naranja"],
                "up-1": ["Manzana"],
            },
            "fragment-links": {
                "river-open": ["River destination, título"],
                "river-line": ["River destination"],
                "harbor-open": ["Harbor destination, título"],
                "harbor-line": ["Harbor destination", CLOSED],
            },
            "modal-review": {
                "open": ["Dialog heading, diálogo, modal. Close review dialog, botón"],
                "back": [heading],
                "next": ["No hay otro elemento de ese tipo."],
                "list": [f"{heading}, 1 de 1"],
                "escape": ["Open review dialog, botón"],
                "list-outside": [behind, CLOSED],
            },
            "pass-through": {
                "pass": ["La próxima tecla va a la aplicación."],
                "second-arrow": ["La corriente baja despacio."],
                "report": ["Texto abc. Flechas de la página 1, 0, 0, 0., botón", CLOSED],
            },
        }
        silent = {"pass-through": ("pass", "first-arrow", "second-arrow", "report")}
        for name, right in checks.items():
            steps = silent.get(name, tuple(right))
            with self.subTest(name=name):
                self.passes(name, *((step, right.get(step, [])) for step in steps))
                everything = [text for said in right.values() for text in said]
                early = [("start", everything), *((step, []) for step in steps)]
                self.fails(name, *early)
                # and none of the steps can be silent
                for quiet in right:
                    said = [(step, [] if step == quiet else right.get(step, [])) for step in steps]
                    self.fails(name, *said)
        swapped = checks["popup"] | {
            "second-row": ["Entrega oeste, celda"],
            "third-row": ["Entrega sur, celda", CLOSED],
        }
        self.fails("popup", *swapped.items())
        read = checks["modal-review"] | {"list": [f"{heading}, 1 de 1", behind]}
        self.fails("modal-review", *read.items())
        arrows = checks["pass-through"]
        taken = [("pass", arrows["pass"]), ("first-arrow", arrows["second-arrow"])]
        self.fails("pass-through", *taken, ("second-arrow", []), ("report", arrows["report"]))

    # Ten answers are not one for each selection, and the cursor has to move late in every one.
    def test_each_selection_with_a_late_cursor(self) -> None:
        text = "Seleccionado, hola mundo"

        def turns(counts: list[int], late: int = 10) -> Session:
            steps = [(f"select-{place}", [text] * count) for place, count in enumerate(counts)]
            made = session(*steps, ("close", [CLOSED]))
            marks = [Phrase(place * 10 * SECOND + 1, "late-cursor") for place in range(late)]
            made.steps.extend(marks)
            made.steps.sort(key=lambda step: step.at)
            return made

        CHECKS["late-cursor"](turns([1] * 10))
        for wrong in (turns([0, 2, *[1] * 8]), turns([1] * 10, late=9), turns([1] * 9)):
            with self.assertRaises(Wrong):
                CHECKS["late-cursor"](wrong)
        # a reader that leaves without its farewell did not close well
        silent = turns([1] * 10)
        silent.phrases.pop()
        with self.assertRaisesRegex(Wrong, "closed"):
            CHECKS["late-cursor"](silent)

    # The selection is said by itself and when it is asked for, and not twice in one of the steps.
    def test_the_selection_of_the_draft_is_asked_for(self) -> None:
        for text in ("Seleccionado, abc", "Seleccionado, helllo abc", "Seleccionado, hello abc"):
            steps = [("select-draft", [text]), ("ask-selection", [text]), ("after-selection", [])]
            self.passes("mail-asked-selection", *steps)
            self.fails("mail-asked-selection", ("select-draft", [text] * 2), ("ask-selection", []))
            late = [("ask-selection", []), ("after-selection", [text])]
            self.fails("mail-asked-selection", steps[0], *late)

    # Each answer belongs to its key, also when the whole list is the right one.
    def test_an_answer_in_another_step_is_refused(self) -> None:
        answers = {"word": "sol", "leave": None, "close": "Fin."}
        right = session(("word", ["sol", "ruido"]), ("leave", ["Archivo"]), ("close", ["Fin."]))
        late = session(("word", []), ("leave", ["sol"]), ("close", ["Fin."]))
        known = ("sol", "Fin.").__contains__
        expect_each(right, answers, known)
        with self.assertRaisesRegex(Wrong, "word"):
            expect_each(late, answers, known)

    # The cursor that comes after the answer is of another question.
    def test_a_cursor_after_the_answer_does_not_count(self) -> None:
        steps = [(f"select-{place}", ["Seleccionado, hola mundo"]) for place in range(10)]
        made = session(*steps, ("close", [CLOSED]))
        answers = [phrase.at for phrase in made.phrases if phrase.text != CLOSED]
        made.steps.extend(Phrase(at + 1, "late-cursor") for at in answers)
        made.steps.sort(key=lambda step: step.at)
        with self.assertRaises(Wrong):
            CHECKS["late-cursor"](made)

    # What was said before a key is not its answer, although the phrases have the same order.
    def test_each_arrow_after_a_burst_has_its_line(self) -> None:
        def steps(
            burst: list[str], route: list[str], stop: list[str]
        ) -> list[tuple[str, list[str]]]:
            before = [("line-before", ["Old route"]), ("back", ["Departure"]), ("burst", burst)]
            return [*before, ("route", route), ("stop", stop), ("focus", ["Confirm trip, botón"])]

        self.passes("chromium-burst", *steps([], ["Forest route"], ["Lake station"]))
        self.fails("chromium-burst", *steps(["Forest route", "Lake station"], [], []))
        self.fails("chromium-burst", *steps([], ["Old route", "Forest route"], ["Lake station"]))

    def test_each_key_of_the_history_answers(self) -> None:
        added, replaced = "Llegó una ficha nueva.", "Este reemplazo no se añade."
        notice = "Aviso explícito del documento."
        first = [
            ("polite", ["Entrega confirmada."]),
            ("duplicate", ["Pago recibido."]),
            ("urgent", ["Atención inmediata."]),
            ("atomic", ["Saldo disponible: cinco pesos"]),
            ("off", []),
            ("replacement", ["Ficha pendiente."]),
            ("removal", [replaced]),
            ("addition", [added]),
        ]
        end = [("previous", [replaced]), ("next", [added, CLOSED])]
        self.passes("live-regions", *first, ("notice", [notice]), ("last", [added]), *end)
        self.fails("live-regions", *first, ("notice", [notice, added]), ("last", []), *end)

    # A value is said in its own step, and the number of a cause or the next value do not count.
    def test_each_value_of_the_slider(self) -> None:
        def steps(**said: list[str]) -> list[tuple[str, list[str]]]:
            names = ["12.75", "37.5", "repite", "81.25", "pierde", "25"]
            marks = ["valor-12.75", "valor-37.5", "repite-37.5", "valor-81.25"]
            marks += ["pierde-foco", "valor-25-sin-foco"]
            usual = {"12.75": ["12,75"], "37.5": ["37,5"], "81.25": ["81.25"]}
            usual["pierde"] = ["Otro control, botón"]
            given = usual | {key.replace("_", "."): value for key, value in said.items()}
            return [
                (f"{mark} foco_deslizador=True", given.get(name, []))
                for name, mark in zip(names, marks, strict=True)
            ]

        self.passes("value-slider", *steps())
        self.fails("value-slider", *steps(pierde=["Volumen 25."]))
        self.fails("value-slider", *steps(**{"25": ["25"]}))
        # only the repetition of 37.5 is announced
        self.fails("value-slider", *steps(repite=["37,5"], **{"37_5": []}))
        # the repetition is announced too, or a value comes twice in its own step
        self.fails("value-slider", *steps(repite=["37,5"]))
        self.fails("value-slider", *steps(**{"12_75": ["12,75", "12,75"]}))

    # The application notes the step after the change, and the voice may be a little before.
    def test_the_loaded_steps_of_the_slider_have_a_cause(self) -> None:
        folder = Path(self.enterContext(__import__("tempfile").TemporaryDirectory()))
        marks = ["valor-12.75", "valor-37.5", "valor-81.25", "pierde-foco"]
        said = ["12,75", "37,5", "81,25", "Otro control"]
        steps = "".join(f"{place * 10 * SECOND} {mark} x\n" for place, mark in enumerate(marks))
        (folder / "run.pasos").write_text(steps, encoding="utf-8")
        (folder / "run.tramos").write_text("", encoding="utf-8")
        (folder / "run.dichos").write_text("25\t81,25\n", encoding="utf-8")
        times = "".join(f"{place * 10 * SECOND + 5}\t{text}\n" for place, text in enumerate(said))
        (folder / "run.dichos.times").write_text(times, encoding="utf-8")
        CHECKS["value-slider"](Session.load(folder / "run.dichos", folder / "run"))
        script = (ACCEPTANCE.parent / "measure-text.sh").read_text(encoding="utf-8")
        self.assertIn('judge.py" value-slider', script)

    # The role of a paragraph does not tell what is written in it.
    def test_the_paragraphs_of_writer_are_read(self) -> None:
        second, blank = "Horizonte claro.", "en blanco"
        cut = LONG_LINE.index("camino", 80)
        first_line, wrapped = LONG_LINE[:cut], LONG_LINE[cut:]
        steps = {
            "take-focus": "El primer día.",
            "down-second": second,
            "down-blank": blank,
            "down-long": first_line,
            "down-wrapped": wrapped,
            "up-long": first_line,
            "up-blank": blank,
            "up-second": second,
            "end": blank,
            "right-next": blank,
            "left-back": blank,
            "enter": blank,
            "letter": "x",
            "backspace": "x",
            "join": second,
            "first": "El primer día.",
            "last": "Última nota.",
            "up-again": wrapped,
            "select": "Seleccionado, Última nota.",
        }
        said = [(step, [text]) for step, text in steps.items()]
        said.insert(-1, ("where", ["Documento, párrafo", wrapped]))
        self.passes("writer-paragraphs", *said)
        # the reader that never left the first paragraph does not read it again
        kept = [("start", ["ventana", "El primer día."]), ("take-focus", []), *said[1:]]
        self.passes("writer-paragraphs", *kept)
        left = [("start", ["El primer día.", "panel raíz"]), ("take-focus", []), *said[1:]]
        self.fails("writer-paragraphs", *left)
        longer = (("down-long", LONG_LINE), ("down-wrapped", LONG_LINE), ("letter", "texto"))
        for step, wrong in longer:
            with self.subTest(step=step):
                broken = [(name, [wrong] if name == step else texts) for name, texts in said]
                self.fails("writer-paragraphs", *broken)
        # the paragraph repeated by the three arrows at once
        repeated = {"down-long", "down-wrapped", "up-long", "up-again", "where"}
        broken = [
            (name, ["párrafo", LONG_LINE] if name == "where" else [LONG_LINE])
            if name in repeated
            else (name, texts)
            for name, texts in said
        ]
        self.fails("writer-paragraphs", *broken)
        for place in (0, 1, 11, 17, 18):
            for wrong in (["párrafo"], []):
                broken = [*said[:place], (said[place][0], wrong), *said[place + 1 :]]
                self.fails("writer-paragraphs", *broken)

    # What the menu said before the keys is not an answer.
    def test_a_menu_that_is_silent_after_the_keys_fails(self) -> None:
        names = [f"Programa {number}" for number in range(4)]
        self.passes("slow-menu", *((f"key-{place}", [name]) for place, name in enumerate(names)))
        self.fails("slow-menu", ("start", names), ("key-Down", [CLOSED]))
        # one name said three times before the key and once after it is one answer
        rest = [(f"key-{place}", []) for place in range(3)]
        self.fails("slow-menu", ("start", names[:1] * 3), ("key-Down", names[:1]), *rest)
        # and so are all of them after the first key, or the same one after each key
        self.fails("slow-menu", ("key-Down", names), *rest)
        self.fails("slow-menu", *((f"key-{place}", names[:1]) for place in range(4)))
        # nor may it be silent from the fifth one on
        whole = [(f"key-{place}", [name]) for place, name in enumerate([*names, "Programa 4"])]
        self.passes("slow-menu", *whole)
        self.fails("slow-menu", *whole[:4], ("key-4", []))
        # in a burst the last answer is enough
        burst = session(("start", []), ("key-end", names[3:]))
        burst.steps[1:1] = [Phrase(burst.steps[1].at - place, "key-Down") for place in (3, 2, 1)]
        CHECKS["slow-menu"](burst)

    def test_a_page_is_read_to_its_end(self) -> None:
        units = [
            "",
            " y uno",
            " y dos",
            " y tres",
            " y cuatro",
            " y cinco",
            " y seis",
            " y siete",
            " y ocho",
            " y nueve",
        ]
        teens = judge_reading.LOW_NUMBERS[10:19]
        twenties = judge_reading.LOW_NUMBERS[20:]
        tens = [f"{ten}{unit}" for ten in ("treinta", "cuarenta", "cincuenta") for unit in units]
        names = [*NUMBERS, *teens, "veinte", *twenties, *tens, "sesenta"]
        lines = [f"Renglón {name}." for name in names]
        self.passes(
            "page-reading",
            ("start", ["Documento cargado"]),
            ("reload", ["Renglón uno.", "Documento cargado, Lista", *lines]),
        )
        # F5 did nothing, and the first load was read whole
        self.fails("page-reading", ("start", ["Documento cargado", *lines]), ("reload", []))
        self.fails("page-reading", ("reload", ["Documento cargado, Lista", *lines[:1]]))
        self.fails("page-reading", ("reload", ["Documento cargado", *lines[:5], *lines[4:]]))
        swapped = [lines[0], lines[2], lines[1], *lines[3:]]
        invented = [*lines[:10], "Renglón inventado.", *lines[11:]]
        for wrong in (swapped, invented):
            self.fails("page-reading", ("reload", ["Documento cargado", *wrong]))

    def test_the_second_control_goes_on(self) -> None:
        first, second, third = re.findall(r"[^.]+\.", judge_reading.NOTE)
        left = f"de la nota{first.partition('de la nota')[2]} "
        begin = (("start", [f"{first} ", second]), ("ffe3", []))
        steps = (*begin, ("ffe3", [left, f"{second} ", third, CLOSED]))
        sounds = [(8, 10.2), (20.1, 29)]
        self.passes("pause", *steps, sounds=sounds)
        self.fails("pause", *steps, sounds=[(8, 10.2)])
        self.fails("pause", *steps, sounds=[(8, 15), (20.1, 29)])
        self.fails("pause", *steps, sounds=[(8, 10.2), (20.1, 21.6)])
        # a sentence is missing, or is said in another order
        for said in ([], [third], [second, third], [left, third], [left, second], [second, left]):
            with self.subTest(said=said):
                self.fails("pause", *begin, ("ffe3", said), sounds=sounds)
        check = (ACCEPTANCE / "reader/check-pause.sh").read_text(encoding="utf-8")
        self.assertIn(f">{judge_reading.NOTE}</textarea>", check)

    def test_no_part_of_a_long_sentence_is_missing(self) -> None:
        parts = [
            " ".join(f"dato{number}" for number in span)
            for span in (range(1, 525), range(525, 1032), range(1032, 1101))
        ]
        there = [*parts, "Última oración."]
        # the reader may ask in advance for what follows each part
        alone = {step: [there[place]] for step, place in judge_reading.LONG_JUMPS.items()}
        ahead = {step: there[place : place + 2] for step, place in judge_reading.LONG_JUMPS.items()}
        for right in (alone, ahead):
            right["read"] = ["Primera oración. ", *right["read"]]
            right |= {"again-4": ["No hay más texto."], "close": [CLOSED]}
            self.passes("long-sentence", *right.items())
            for step in judge_reading.LONG_JUMPS:
                # a key without an answer, or with the one of another place
                for wrong in ([], there[:1] * 2, [parts[0], parts[2]]):
                    with self.subTest(step=step, wrong=len(wrong)):
                        self.fails("long-sentence", *(right | {step: wrong}).items())
            self.fails("long-sentence", *(right | {"again-4": []}).items())
            self.fails("long-sentence", *(right | {"read": right["read"][1:]}).items())
        # the sentence was not divided, so nothing was jumped
        whole = " ".join(parts)
        joined = {"read": ["Primera oración. ", whole], "next-1": [there[3]], "back-1": [whole]}
        silent = {step: [] for step in alone}
        self.fails("long-sentence", *(silent | joined | {"again-1": [there[3]]}).items())
        # a part that lacks a word is not whole
        cut = {
            step: [text.replace("dato600 ", "") for text in said] for step, said in alone.items()
        }
        self.fails("long-sentence", *cut.items())

    # An arrow that the page should have and the reader took is not made up by another one.
    def test_each_arrow_of_the_web_modes_has_one_owner(self) -> None:
        report = (
            "Texto abxc. Flechas de la página 0, 1, 1, 1. Editor con {}. Con foco fijado., botón"
        )
        steps = {
            "link": ["Enlace de la orilla, enlace"],
            "browse-arrow": ["La corriente baja despacio."],
            "editor": ["Editor de contenido, campo de texto"],
            "editor-arrow": [],
            "pin-browse": ["Modo navegación."],
            "pinned-browse-arrow": ["abxc"],
            "second-link": ["Enlace de la plaza, enlace"],
            "pinned-link-arrow": ["Enlace de la plaza"],
            "pin-focus": ["Modo foco."],
            "pinned-focus-arrow": [],
            "pinned-next-arrow": [],
            "report": [report.format("abc"), CLOSED],
        }
        self.passes("web-modes", *steps.items())
        swapped = {"editor-arrow": ["abc"], "pinned-browse-arrow": []}
        late = {"report": [report.format("abxc"), CLOSED]}
        for wrong in (swapped, late, {"pin-focus": []}, {"pinned-focus-arrow": ["Enlace"]}):
            with self.subTest(wrong=wrong):
                self.fails("web-modes", *(steps | wrong).items())

    def test_the_window_interrupts_the_reading(self) -> None:
        lines = [f"Oración número {name}, bastante corta." for name in NUMBERS]
        notice = "Aviso del programa, ventana"
        self.passes("notice-in-reading", ("start", [*lines[:3], notice, *lines[2:]]))
        for said in ([CLOSED], lines, [*lines, notice], [*lines[:3], notice, lines[2]]):
            self.fails("notice-in-reading", ("start", said))

    # The order is the one of the voice, also inside one phrase.
    def test_the_lines_of_a_frame_keep_their_order(self) -> None:
        river, harbor = "The river rises on Tuesday.", "The harbor reopens on Friday."
        start, end = "Entrada a marco, River forecast.", "Salida de marco, River forecast."
        before, after = "Before the embedded document.", "After the embedded document."
        steps = [[before], [f"{start} {river}"], [harbor], [f"{end} {after}", CLOSED]]

        def lines(*said: list[str]) -> list[tuple[str, list[str]]]:
            return [(f"frame-line-{number}", texts) for number, texts in enumerate(said)]

        self.passes("web-frame", *lines(*steps))
        together = [f"{start} {harbor} {river}"]
        self.fails("web-frame", *lines(steps[0], together, [], steps[3]))
        # both lines with one key, and none with the next
        at_once = [f"{start} {river}", harbor]
        self.fails("web-frame", *lines(steps[0], at_once, [], steps[3]))
        backwards = [f"{end} {river} {river}"]
        self.fails("web-frame", *lines(steps[0], backwards, [harbor], [f"{start} {after}", CLOSED]))

    # What was said with the key before is not the answer to this one.
    def test_each_jump_has_its_own_answer(self) -> None:
        def category(name: str, *listed: str) -> list[tuple[str, list[str]]]:
            first, second = listed[-2:]
            places = [f"{text}, {place} de {len(listed)}" for place, text in enumerate(listed, 1)]
            jumps = [("next-1", first), ("next-2", second), ("previous", first)]
            moves = [("list", places[0]), *((f"down-{n}", p) for n, p in enumerate(places[1:], 1))]
            end = [("close", "Lista del documento cerrada.")]
            return [(f"{name}-{step}", [text]) for step, text in (*jumps, *moves, *end)]

        steps = [
            *category("heading", "First heading, título", "Second heading, título"),
            *category("link", "First link, enlace", "Second link, enlace"),
            *category(
                "form",
                "Start category review, botón",
                "First field, campo de texto",
                "Second field, campo de texto",
            ),
            *category("table", "First timetable, tabla", "Second timetable, tabla"),
            ("end", [CLOSED]),
        ]
        self.passes("web-categories", *steps)
        early = [(steps[0][0], steps[0][1] + steps[1][1]), (steps[1][0], []), *steps[2:]]
        self.fails("web-categories", *early)

    # The option was already read with the page, so only what comes with its focus counts.
    def test_the_option_is_said_with_its_focus(self) -> None:
        reading, focus = ("line", ["Valle virtual"]), "Valle virtual, elemento de lista"
        self.passes("web-context", reading, ("virtual-option", [focus, "veintitrés de noventa"]))
        self.fails("web-context", reading, ("virtual-option", ["veintitrés de noventa"]))
        self.fails(
            "web-context", ("line", [focus, "veintitrés de noventa"]), ("virtual-option", [])
        )

    # The rows of the files come one by one, and not all of them with the window.
    def test_each_arrow_says_its_file(self) -> None:
        rows = [f"{name}, celda" for name in ("alfa", "beta", "nota.txt")]
        names = ("first", "second", "third", "close")
        window = f"files - Thunar, ventana. {rows[0]}"
        right = dict(zip(names, ([window], rows[1:2], rows[2:], [CLOSED]), strict=True))
        self.passes("thunar-rows", *right.items())
        everything = {name: [] for name in names} | {"first": [window, *rows[1:]]}
        for wrong in (
            everything,
            right | {"third": []},
            right | {"second": rows[2:], "third": rows[1:2]},
            right | {"third": [], "close": rows[2:]},
        ):
            with self.subTest(wrong=wrong):
                self.fails("thunar-rows", *wrong.items())


class ProgramTests(unittest.TestCase):
    def test_only_the_capitals_have_a_tone(self) -> None:
        judge = load("capitals/judge-capitals.py").judge
        presses = [SECOND * 5 * place for place in range(4)]
        said = [(press + 5, letter) for press, letter in zip(presses, "BcDe", strict=True)]
        right = [presses[0] + 9, presses[2] + 9]
        self.assertIsNone(judge(said, presses, right))
        at_once = [(presses[0] + 5, letter) for letter in "BcDe"]
        extra = [*right, presses[3] + 2 * SECOND]
        for letters, tones in (
            (said, []),
            (said[:2], right),
            (said, presses),
            (at_once, right),
            (said, extra),
        ):
            self.assertTrue(judge(letters, presses, tones))

    # Three times the frequency also repeats the period of the tone, and is another tone.
    def test_a_harmonic_is_not_the_tone(self) -> None:
        find = load("lib/tones.py").find_tones
        rate = 48_000

        def sound(hertz: int) -> array[float]:
            quiet = [0.0] * 4_800
            wave = [0.3 * math.sin(2 * math.pi * hertz * at / rate) for at in range(4_800)]
            return array("f", [*quiet, *wave, *quiet])

        for hertz in (500, 1_000, 1_500):
            with self.subTest(hertz=hertz):
                [(found, start)] = find(sound(hertz), (500, 1_000, 1_500))
                self.assertEqual(found, hertz)
                self.assertAlmostEqual(start, 4_800, delta=480)
                self.assertEqual(find(sound(3 * hertz), (hertz,)), [])

    # Without a tone there is no evidence of it.
    def test_no_tone_is_invented(self) -> None:
        tones = load("web-modes/check-web-mode-tones.py")
        keys = {
            name: place * SECOND
            for place, name in enumerate(
                name for step, following, _ in tones.EXPECTED for name in (step, following)
            )
        }
        with self.assertRaises(SystemExit):
            tones.match([], keys)
        heard = [(hertz, keys[step] + 5) for step, _, hertz in tones.EXPECTED]
        self.assertEqual(
            [found["ns"] for found in tones.match(heard, keys)], [at for _, at in heard]
        )
        # the tone of the other mode beside the right one says nothing
        with self.assertRaises(SystemExit):
            tones.match([*heard, (1500 - heard[0][0], heard[0][1] + 5)], keys)

    # Eight phrases before the first step are not the answers of the steps.
    def test_each_step_of_cinnamon_has_its_answer(self) -> None:
        check = load("reader/check-cinnamon.py")
        names = [
            "letter a",
            "title",
            "where am I",
            "menu",
            "search t",
            "down",
            "change window",
            "escape",
        ]
        marks = [(name, place * SECOND) for place, name in enumerate(names)]
        times = (
            Path(self.enterContext(__import__("tempfile").TemporaryDirectory())) / "speech.times"
        )
        times.write_text(
            "".join(f"{at + 5}\tsomething\n" for name, at in marks if name != "escape")
        )
        self.assertEqual(check.silent_steps(times, marks), [])
        times.write_text("-5\tsomething\n" * 8)
        self.assertEqual(set(check.silent_steps(times, marks)), check.ANSWERED)

    # Releases alone are not presses, and each failure keeps its own name.
    def test_the_keys_of_a_compositor_are_compared_whole(self) -> None:
        check = load_functions("compositors/check-compositor.py", "pairs", "verify")
        both = lambda *keys: " ".join(f"press {key} release {key}" for key in keys)
        right = {
            "typing": "press a release a press Shift_L press B release B release Shift_L",
            "command": "",
            "after": both("c"),
            "double": both("Insert"),
            "layout": both("ntilde"),
            "return": both("d"),
            "captured": "",
            "killed": both("e"),
            "terminal": "",
            "toggle": both("ntilde", "semicolon"),
            "left": "4",
            "home": ("1", "1"),
            "keypad": both("Num_Lock", "KP_1", "Num_Lock", "KP_End"),
            "speech": "a\nc\nñ\nd",
        }
        verify = check["verify"]
        self.assertEqual(verify(dict(right), "insert"), {})
        for name, value in (
            ("keypad", "release KP_1 release KP_End"),
            ("terminal", both("x")),
            # the second reader was not there, so its key came to the window
            ("captured", both("t")),
            ("left", "1"),
            ("toggle", both("semicolon", "semicolon")),
        ):
            with self.subTest(name=name):
                wrong = verify(right | {name: value, "killed": ""}, "insert")
                self.assertEqual(set(wrong), {"killed", "terminals" if name == "left" else name})

    def test_the_password_of_the_screen_is_not_heard(self) -> None:
        with mock.patch.dict(sys.modules, {"pexpect": ModuleType("pexpect")}):
            check = load("compositors/check-seat.py")
        trace = "0\tCheck before lock\n0\tpassword field, editable\n0\tCheck after unlock\n"

        # Run the whole profile over a trace, without any machine.
        same = "ActiveState=active\nMainPID=41\nNRestarts=0\nInvocationID=ab\n41 blindtext\n"

        def profile(said: str, *owners: str) -> None:
            answers = iter(owners or (same, same))
            seat = check.LiveSeat.__new__(check.LiveSeat)
            seat.command = lambda _command: said
            seat.key = seat.speech_probe = lambda _value: None
            seat.owner = lambda: next(answers)
            seat.check_profile("insert", "insert")

        profile(trace)
        # the trace may be right and come from a reader that started again in the middle
        for old, new in (("=41", "=42"), ("=0", "=1"), ("=ab", "=cd"), ("InvocationID=ab\n", "")):
            with self.subTest(new=new), self.assertRaises(SystemExit):
                profile(trace, same, same.replace(old, new))
        letters = trace.replace("0\tpassword", "1\tl\n2\ti\n0\tpassword")
        word = trace.replace("0\tpassword", "1\tLive\n0\tpassword")
        late = [f"{trace}{letters}" for letters in ("9\tl\n9\ti\n9\tv\n9\te\n", "9\te\n")]
        crossed = trace.replace("0\tCheck after", "1\tl\n1\ti\n0\tCheck after")
        apart = [f"{trace}9\tl i v e\n", f"{trace}9\tCampo, l-i-v-e.\n", f"{trace}9\tdice «live»\n"]
        around = [f"{trace}" + "".join(f"9\tletra {letter}\n" for letter in "live")]
        around.append("0\tCheck before lock\n0\tCheck after unlock\n")
        for said in (letters, word, f"{trace}9\tlive\n", *late, crossed, *apart, *around):
            with self.subTest(said=said), self.assertRaises(SystemExit):
                profile(said)


class SetupTests(unittest.TestCase):
    # The K alone, empty lists or the volume axis are not the behaviour that is asked.
    def test_the_wheels_and_the_volume_axis_are_compared(self) -> None:
        check = load_functions(
            "reader/check-own-keyboard.py", "verify", "turns_kept", "volume_ignored", "LOCKS"
        )
        sent = ((1, 37, 1), (1, 37, 0), (2, 8, 1), (2, 6, -1))
        got = [f"got type={kind} code={code} value={value}" for kind, code, value in sent]
        after = "libinput after"
        axis = [f"{after} volume: []", f"{after} key: [300]", f"{after} wheel: [404, 403]"]
        self.assertTrue(check["turns_kept"](got))
        self.assertTrue(check["volume_ignored"](axis))
        small = ["got type=2 code=11 value=120", "got type=2 code=12 value=-120"]
        self.assertTrue(check["turns_kept"]([*got[:3], small[0], got[3], small[1]]))
        stuck, twice = [*got, got[0]], [*got, got[2]]
        backwards = [got[1], got[0], *got[2:]]
        volume = [*got, "got type=3 code=32 value=50"]
        for wrong in (got[:2], got[:3], volume, stuck, twice, backwards):
            self.assertFalse(check["turns_kept"](wrong))
        empty = [f"{after} {name}: []" for name in ("volume", "key", "wheel")]
        for wrong in (empty, [f"{after} volume: [300]", *axis[1:]]):
            self.assertFalse(check["volume_ignored"](wrong))
        results = {
            "locks": [
                f"{said} Scroll Lock off." if ". " in said else said for said in check["LOCKS"]
            ],
            "terminal_stop": ("S", "press a release a"),
            "terminal_of_root": ("press a release a", ["a"]),
            "wheels": (got[:2], []),
            "volume_axis": empty,
            "nothing_captured": ("press a release a", ["shortcuts are not available"]),
        }
        self.assertEqual(check["verify"](results), ["wheels", "volume_axis"])

    # Relative paths are taken from the folder of the call, and not from the output.
    def test_the_slow_menu_takes_relative_paths(self) -> None:
        import os
        import shutil
        import subprocess
        import tempfile

        folder = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        script = folder / "scripts/acceptance/reader/check-cinnamon-menu.sh"
        script.parent.mkdir(parents=True)
        shutil.copy(ACCEPTANCE / "reader/check-cinnamon-menu.sh", script)
        # nothing of the machine is used: sudo, the deadline and the silent session only answer
        programs = {
            "bin/sudo": "exit 0",
            "bin/timeout": 'shift 3; exec "$@"',
            "scripts/audio-null.sh": 'printf "%s\\n" "$READER" "$MENU" "$EXT" >"$O/paths"',
            "reader-binary": "exit 0",
        }
        for name, body in programs.items():
            (folder / name).parent.mkdir(exist_ok=True)
            (folder / name).write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
            (folder / name).chmod(0o755)
        (folder / "menu").mkdir()
        (folder / "extension").mkdir()
        environment = os.environ | {
            "PATH": f"{folder / 'bin'}:{os.environ['PATH']}",
            "MENU": "menu",
            "EXT": "extension",
        }
        command = ["bash", str(script), "output", "reader-binary", "1000", "0"]
        subprocess.run(command, cwd=folder, env=environment, capture_output=True, check=False)
        paths = (folder / "output/paths").read_text(encoding="utf-8").splitlines()
        expected = [str(folder / name) for name in ("reader-binary", "menu", "extension")]
        self.assertEqual(paths, expected)

    # A unit with the same name may be of somebody else, so only the ones of this run are stopped.
    def test_only_the_units_of_this_run_are_stopped(self) -> None:
        import subprocess

        names = ("stop_session", "has_ended", "CREATED", "SESSIONS")
        space = load_functions("reader/check-two-keyboards.py", *names)
        # both lists are written together with another one
        space |= {"subprocess": subprocess, "SESSIONS": [], "OTHER_UNIT": "other", "UNIT": "own"}
        space["wait_for"] = lambda *_: None
        for created, stopped in (([], []), (["own"], ["own"])):
            space["CREATED"][:] = created
            with mock.patch.object(subprocess, "run") as run:
                space["stop_session"]()
            asked = [name for call in run.call_args_list for name in call.args[0][2:]]
            self.assertEqual(asked, stopped)

    # A terminal that stays closed, or a session that goes on, is told, and the other steps are
    # still taken.
    def test_what_is_left_of_the_keyboards_is_told(self) -> None:
        import subprocess

        check = load("reader/check-two-keyboards.py")
        prompt = check.PROMPTS[0]
        done: list[list[str]] = []

        def system(answers: dict[str, tuple[int, str]]) -> AbstractContextManager[object]:
            def run(command: list[str], **_: object) -> subprocess.CompletedProcess[str]:
                done.append(command)
                status, text = answers.get(command[1], (0, ""))
                return subprocess.CompletedProcess(command, status, text, "")

            return mock.patch.object(subprocess, "run", run)

        states = (("masked-runtime\n", prompt), ("", "not known"), ("disabled\n", None))
        for state, error in states:
            check.OPENED[:], check.MASKED[:], check.SESSIONS[:] = [2], [prompt], []
            with (
                self.subTest(state=state),
                system({"unmask": (1, ""), "is-enabled": (1, state)}),
                mock.patch.object(check, "show_terminal") as shown,
                mock.patch.object(check, "take_back_permissions") as taken,
            ):
                if error:
                    with self.assertRaisesRegex(SystemExit, error):
                        check.close_session()
                else:
                    check.close_session()
                self.assertTrue(shown.called and taken.called)
        # nobody takes a prompt whose state is not known, and one that was masked is not ours
        for state, masked in (("", None), ("masked\n", []), ("enabled\n", check.PROMPTS)):
            check.MASKED[:] = []
            with system({"is-enabled": (1, state)}):
                if masked is None:
                    self.assertRaises(SystemExit, check.mask_prompts)
                else:
                    check.mask_prompts()
            self.assertEqual(check.MASKED, masked or [])
        check.CREATED[:] = [check.UNIT]
        for answers, sessions, ended in (
            ({"is-active": (0, "")}, [], False),
            ({"is-active": (3, ""), "--no-legend": (0, "7 1000 x tty2\n")}, ["7"], False),
            ({"is-active": (3, ""), "--no-legend": (0, "8 1000 x tty2\n")}, ["7"], True),
        ):
            check.SESSIONS[:] = sessions
            with self.subTest(answers=answers), system(answers):
                self.assertEqual(check.has_ended(), ended)

    # Each letter has its step and its order.
    def test_the_letters_of_both_keyboards_have_their_place(self) -> None:
        check = load("reader/check-two-keyboards.py")
        marks = [
            (name, place * SECOND) for place, name in enumerate(("typing", "command", "return"))
        ]
        said = check.said_by_step(["-1\thello", "5\ta", f"{2 * SECOND}\td"], marks)
        self.assertEqual(said, {"": ["hello"], "typing": ["a"], "command": [], "return": ["d"]})
        ctrl_s = "press Control_L press s release s release Control_L"
        right = {
            "typing": "press a release a press Shift_L press S release S release Shift_L",
            "command": "",
            "both": ctrl_s,
            "unplugged": ctrl_s,
            "elsewhere": "",
            "other": "xy",
            "return": "press d release d",
        }
        self.assertEqual(check.judge(right, said), 0)
        self.assertEqual(check.judge(right | {"other": "yx"}, said), 1)
        for wrong in (
            {"typing": [], "command": ["a"]},
            {"typing": ["d"], "return": ["a"]},
            {"command": ["x"]},
        ):
            with self.subTest(wrong=wrong):
                self.assertEqual(check.judge(right, said | wrong), 1)

    # A notice after each key is not an answer, and the key has to reach the window whole.
    def test_the_first_keys_of_cinnamon_are_known(self) -> None:
        check = load("reader/check-cinnamon.py")
        marks = [("letter a", 0), ("title", SECOND)]
        times = (
            Path(self.enterContext(__import__("tempfile").TemporaryDirectory())) / "speech.times"
        )
        right, notice = ("a", "Key window, ventana"), ("something", "something")
        both = "press a release a"
        for texts, typed, count in (
            (right, both, 0),
            (right, "", 1),
            (right, "press a", 1),
            (notice, both, 2),
            (right[::-1], both, 2),
        ):
            with self.subTest(texts=texts, typed=typed):
                lines = [f"{at + 5}\t{text}" for (_, at), text in zip(marks, texts, strict=True)]
                times.write_text("\n".join(lines), encoding="utf-8")
                self.assertEqual(len(check.wrong_answers(times, marks, typed)), count)

    # A computer that was not put back is told, whatever the check said, and every step is taken.
    def test_the_end_of_the_uninstaller_check_is_whole(self) -> None:
        import os
        import subprocess

        source = (ACCEPTANCE / "reader/check-uninstall.sh").read_text(encoding="utf-8")
        ending = re.search(r"^unfinished=.*?^finish\(\) \{.*?^\}", source, re.DOTALL | re.MULTILINE)
        self.assertIsNotNone(ending)
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        programs = folder / "bin"
        programs.mkdir()
        # nothing of the machine is touched: each program only writes that it was called
        for name in ("cp", "rm", "rmdir", "udevadm", "loginctl", "sleep", "pkill", "userdel"):
            program = programs / name
            program.write_text(
                f'#!/bin/sh\necho "{name} $*" >>"{folder}/calls"\n'
                f'case "{name} $*" in *"$FAILS"*) exit 1 ;; esac\n'
            )
            program.chmod(0o755)
        saved = folder / "saved"
        saved.mkdir()
        (saved / "note").touch()
        script = (
            f'saved="{saved}" permitted=1 permit=/permit rule=/rule rule_note=/rule-note '
            f"account=tester place=/place\n{ending[0]}\ntrap finish EXIT\nexit $1\n"
        )
        for fails, check, status in (
            ("nothing", 0, 0),
            ("nothing", 3, 3),
            ("cp -p", 0, 1),
            ("userdel", 0, 1),
            ("udevadm", 3, 1),
        ):
            (folder / "calls").unlink(missing_ok=True)
            done = subprocess.run(
                ["bash", "-c", script, "check", str(check)],
                env=os.environ | {"PATH": f"{programs}:{os.environ['PATH']}", "FAILS": fails},
                capture_output=True,
                text=True,
                check=False,
            )
            calls = (folder / "calls").read_text().splitlines()
            with self.subTest(fails=fails, check=check):
                self.assertEqual(done.returncode, status, done.stderr)
                self.assertIn("rmdir -- /place", calls)
                self.assertIn("rm -f -- /permit", calls)
                self.assertEqual(f"rm -rf -- {saved}" in calls, status == check)
                self.assertEqual(str(saved) in done.stderr, status != check)


# Take some functions of a program that needs a virtual machine to be loaded whole.
def load_functions(path: str, *names: str) -> dict[str, Any]:
    import ast

    tree = ast.parse((ACCEPTANCE / path).read_text(encoding="utf-8"))
    tree.body = [
        node
        for node in tree.body
        if (isinstance(node, ast.FunctionDef) and node.name in names)
        or (isinstance(node, ast.Assign) and getattr(node.targets[0], "id", None) in names)
    ]
    space: dict[str, object] = {"re": __import__("re")}
    exec(compile(tree, path, "exec"), space)  # noqa: S102 # a file of this repository
    return space


if __name__ == "__main__":
    unittest.main()
