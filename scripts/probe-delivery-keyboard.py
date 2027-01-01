#!/usr/bin/python3
"""Tests the delivery and the release of the keyboard, only inside a private gnome session."""

from __future__ import annotations

import os
import selectors
import subprocess
import time
from pathlib import Path
from typing import Any

from gi.repository import Gio, GLib

TIMEOUT_TOTAL = 25.0
TIMEOUT_RPC_MS = 3000
TIMEOUT_MARKER = 7.0
NAME_MONITOR = "org.gnome.Orca.KeyboardMonitor"
NAME_GTK = "org.blindtext.KeyboardTest"
PATH_GTK = "/org/blindtext/KeyboardTest"


def require(condition: bool | None, correspondence: str) -> None:
    if not condition:
        raise RuntimeError(correspondence)


def check_environment() -> tuple[Any, Any, Any]:
    runtime = Path(os.environ.get("XDG_RUNTIME_DIR", ""))
    require(bool(os.environ.get("DBUS_SESSION_BUS_ADDRESS")), "the private bus is missing")
    require(
        runtime.name == "runtime"
        and runtime.parent.name.startswith("blindtext-sesion-monitor-teclado.")
        and runtime.is_dir(),
        "the private runtime of monitor-teclado is needed",
    )
    path_probe = Path(os.environ.get("BLINDTEXT_SONDA_EVENTOS", ""))
    require(
        path_probe.is_absolute() and path_probe.is_file() and os.access(path_probe, os.X_OK),
        "BLINDTEXT_SONDA_EVENTOS has to be the absolute path of a program",
    )
    operation_mode = os.environ.get("BLINDTEXT_PRUEBA_CAPTURA", "")
    require(
        operation_mode
        in (
            "",
            "cierre",
            "matar",
            "desbordar",
            "bloqueos",
            "agrupacion",
            "virtuales",
            "repeticion",
            "total-cierre",
            "total-matar",
            "total-desbordar",
            "doble-simple",
            "doble-rapido",
            "doble-lento",
            "corte-todas",
            "corte-control",
            "aviso-falla",
            "aprendizaje",
        ),
        "unknown capture mode",
    )
    require(
        not (operation_mode and os.environ.get("BLINDTEXT_PRUEBA_DESBORDE")),
        "the capture and the earlier overflow cannot go together",
    )
    return runtime, path_probe, operation_mode


start_total = time.monotonic()
runtime, path_probe, mode_capture = check_environment()
# long phases plus opening and closing.
timeout_total = (
    35.0
    if mode_capture
    in (
        "bloqueos",
        "agrupacion",
        "virtuales",
        "repeticion",
        "total-cierre",
        "total-matar",
        "total-desbordar",
        "doble-simple",
        "doble-rapido",
        "doble-lento",
        "aviso-falla",
    )
    else TIMEOUT_TOTAL
)
if mode_capture == "aprendizaje":
    timeout_total = 70.0
limit_total = start_total + timeout_total
connection_bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
object_name = "org.gnome.Mutter.RemoteDesktop"
path_manager = "/org/gnome/Mutter/RemoteDesktop"
asset_owner = None
path_session = None
keys_pressed = set()
child = None
gui = None
record_gui = None
path_record_gui = runtime / "sonda-gtk-teclado.log"
output_child = bytearray()
pending_child = bytearray()
markers_child = set()
output_collection = False
failure_main = None
mode_overflow = os.environ.get("BLINDTEXT_PRUEBA_DESBORDE") == "1"
path_gate = runtime / "permitir-lectura"
path_shutdown = runtime / "permitir-cierre"
path_reconfigure = runtime / "permitir-reconfigurar"
path_release = runtime / "permitir-liberar"


def read_threshold_repetition() -> int:
    require(os.environ.get("GSETTINGS_BACKEND") == "dconf", "a private dconf GSettings is needed")
    user_profile = Path(os.environ.get("DCONF_PROFILE", ""))
    require(user_profile.is_absolute(), "DCONF_PROFILE has to be an absolute path")
    try:
        runtime_real = runtime.resolve(strict=True)
        profile_real = user_profile.resolve(strict=True)
    except OSError as error:
        raise RuntimeError("the private dconf profile could not be resolved") from error
    require(
        profile_real.is_file() and runtime_real in profile_real.parents,
        "DCONF_PROFILE has to be inside the private runtime",
    )
    settings = Gio.Settings.new("org.gnome.desktop.peripherals.keyboard")
    require(
        settings.get_property("path") == "/org/gnome/desktop/peripherals/keyboard/",
        "the keyboard schema does not use its expected path",
    )
    wait_delay_ms = settings.get_uint("delay")
    require(wait_delay_ms == 500, "the private dconf profile has to set keyboard.delay to 500 ms")
    return wait_delay_ms


threshold_repetition_ms = (
    read_threshold_repetition()
    if mode_capture in ("doble-simple", "doble-rapido", "doble-lento")
    else None
)


def stage(spoken_text: str) -> None:
    print(spoken_text, flush=True)


def rpc(
    destination: str,
    file_path: str,
    interface: str,
    method: str,
    parameters: GLib.Variant | None = None,
    **limits: int,
) -> GLib.Variant:
    """Calls a method of the bus. `limits` has the time limit, `maximum_ms`, and if it is of the
    cleanup, `cleaning`, which does not look at the limit of the whole test."""
    maximum_ms, cleaning = limits.get("maximum_ms", TIMEOUT_RPC_MS), limits.get("cleaning", False)
    remaining_ms = int((limit_total - time.monotonic()) * 1000)
    if cleaning:
        timeout_ms = maximum_ms
    else:
        require(remaining_ms > 0, f"the global time limit ran out before {method}")
        timeout_ms = min(maximum_ms, remaining_ms)
    stage(f"call {method}: start, time limit {timeout_ms} ms")
    startup_state = time.monotonic()
    try:
        response = connection_bus.call_sync(
            destination,
            file_path,
            interface,
            method,
            parameters,
            None,
            Gio.DBusCallFlags.NONE,
            timeout_ms,
            None,
        )
    except Exception as error:
        stage(f"call {method}: error after {time.monotonic() - startup_state:.3f} s: {error!r}")
        raise
    stage(f"call {method}: answer after {time.monotonic() - startup_state:.3f} s")
    return response


def pause(seconds: float) -> None:
    require(time.monotonic() + seconds < limit_total, "the global time limit ran out")
    time.sleep(seconds)


def wait_marker(procedure: subprocess.Popen[bytes] | None, indicator: bytes) -> None:
    descriptor = procedure.stdout.fileno()
    os.set_blocking(descriptor, False)
    upper_bound = min(time.monotonic() + TIMEOUT_MARKER, limit_total)
    selector = selectors.DefaultSelector()
    selector.register(descriptor, selectors.EVENT_READ)
    try:
        while time.monotonic() < upper_bound:
            if indicator in markers_child:
                stage(f"Rust probe: {indicator.decode()}")
                return
            if not selector.select(max(0.0, upper_bound - time.monotonic())):
                break
            try:
                block_segment = os.read(descriptor, 4096)
            except BlockingIOError:
                continue
            require(bool(block_segment), f"the probe closed stdout before {indicator!r}")
            output_child.extend(block_segment)
            pending_child.extend(block_segment)
            require(len(output_child) <= 65536, "the probe went over the limit of output")
            while b"\n" in pending_child:
                text_line, _, remainder = pending_child.partition(b"\n")
                pending_child[:] = remainder
                markers_child.add(bytes(text_line.strip()))
        raise RuntimeError(f"the probe did not say {indicator!r} in time")
    finally:
        selector.close()
        os.set_blocking(descriptor, True)


def inject(symbol: int, pressed_key: bool, cleaning: bool = False) -> None:
    if pressed_key:
        keys_pressed.add(symbol)
    rpc(
        asset_owner,
        path_session,
        object_name + ".Session",
        "NotifyKeyboardKeysym",
        GLib.Variant("(ub)", (symbol, bool(pressed_key))),
        cleaning=cleaning,
    )
    if not pressed_key:
        keys_pressed.discard(symbol)


def keystroke(symbol: int) -> None:
    try:
        inject(symbol, True)
    finally:
        if symbol in keys_pressed:
            inject(symbol, False)


def has_name(name_bus: str, maximum_ms: int = 500) -> bool:
    response = rpc(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        GLib.Variant("(s)", (name_bus,)),
        maximum_ms=maximum_ms,
    ).unpack()
    require(len(response) == 1 and type(response[0]) is bool, "NameHasOwner gave no bool")
    return response[0]


def wait_name_free(require_child_live: bool = False) -> None:
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    while time.monotonic() < upper_bound:
        if require_child_live:
            require(child.poll() is None, "the probe ended before it released the name")
        remaining = int((upper_bound - time.monotonic()) * 1000)
        if remaining <= 0:
            break
        if not has_name(NAME_MONITOR, min(500, remaining)):
            if require_child_live:
                require(child.poll() is None, "the probe ended before the reading was allowed")
            stage("name of the monitor released")
            return
        pause(min(0.01, max(0.0, upper_bound - time.monotonic())))
    raise RuntimeError("the monitor did not release the name in 3 s")


def rpc_gtk(method: str, cleaning: bool = False, maximum_ms: int = 1000) -> GLib.Variant:
    return rpc(
        NAME_GTK, PATH_GTK, NAME_GTK, method, maximum_ms=maximum_ms, cleaning=cleaning
    ).unpack()


def state_gtk(maximum_ms: int = 1000) -> GLib.Variant:
    require(gui.poll() is None, "the GTK application ended before the keyboard was checked")
    response = rpc_gtk("State", maximum_ms=maximum_ms)
    require(
        len(response) == 2 and type(response[0]) is bool and type(response[1]) is str,
        "State of GTK did not give (bool,str)",
    )
    return response


def wait_text(anticipated: str) -> None:
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    matches_from = None
    while time.monotonic() < upper_bound:
        remaining = int((upper_bound - time.monotonic()) * 1000)
        if remaining <= 0:
            break
        active_state, spoken_text = state_gtk(min(1000, remaining))
        require(active_state, "the GTK application lost the focus")
        require(anticipated.startswith(spoken_text), f"GTK got unexpected text: {spoken_text!r}")
        if spoken_text == anticipated:
            if matches_from is None:
                matches_from = time.monotonic()
            if time.monotonic() - matches_from >= 0.05:
                stage(f"GTK text checked: {spoken_text!r}")
                return
        else:
            matches_from = None
        pause(min(0.01, max(0.0, upper_bound - time.monotonic())))
    raise RuntimeError(f"GTK did not get {anticipated!r} in 3 s")


def prepare_gui() -> None:
    global gui, record_gui
    path_helper = Path(__file__).resolve().with_name("probe-gtk-keyboard.py")
    require(path_helper.is_file(), "probe-gtk-keyboard.py is missing next to the driver")
    record_gui = path_record_gui.open("xb")
    gui = subprocess.Popen(
        ["/usr/bin/python3", str(path_helper)],
        stdin=subprocess.DEVNULL,
        stdout=record_gui,
        stderr=subprocess.STDOUT,
        close_fds=True,
    )
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    while time.monotonic() < upper_bound:
        require(gui.poll() is None, "the GTK helper ended when it started")
        remaining = int((upper_bound - time.monotonic()) * 1000)
        if remaining <= 0:
            break
        if has_name(NAME_GTK, min(500, remaining)):
            try:
                state_gtk(min(1000, remaining))
                break
            except GLib.Error as error:
                remote = Gio.DBusError.get_remote_error(error)
                require(
                    remote
                    in (
                        "org.freedesktop.DBus.Error.UnknownObject",
                        "org.freedesktop.DBus.Error.UnknownMethod",
                        "org.freedesktop.DBus.Error.ServiceUnknown",
                        "org.freedesktop.DBus.Error.NameHasNoOwner",
                    ),
                    f"the start of GTK failed: {error!r}",
                )
        pause(0.01)
    else:
        raise RuntimeError("the GTK helper did not publish its name in 3 s")
    require(time.monotonic() < upper_bound, "the time limit to publish GTK ran out")
    require(
        rpc_gtk("Prepare", maximum_ms=3000) == (), "Prepare of GTK did not give an empty answer"
    )
    pause(0.1)  # lets present/grab_focus finish before the focus is corrected.
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    repaired_state = False
    while time.monotonic() < upper_bound:
        remaining = int((upper_bound - time.monotonic()) * 1000)
        if remaining <= 0:
            break
        active_state, spoken_text = state_gtk(min(1000, remaining))
        require(spoken_text == "", "GTK was not empty before the grabs were enabled")
        if active_state:
            stage("GTK is active, and its entry is focused and empty before Rust opens")
            wait_text("")
            return
        if not repaired_state:
            keystroke(65307)  # Escape closes the overview, if it was open.
            try:
                inject(65513, True)  # Alt_L
                keystroke(65289)  # Tab
            finally:
                if 65513 in keys_pressed:
                    inject(65513, False)
            repaired_state = True
        pause(0.02)
    raise RuntimeError("GTK did not get an active window and the focus in 3 s")


def collect_child(source_code: int = 0, indicator: str | None = None) -> None:
    global output_collection
    remaining = max(0.0, min(10.0, limit_total - time.monotonic()))
    require(remaining > 0, "the global time limit ran out before the probe was collected")
    output_final, _ = child.communicate(timeout=remaining)
    output_collection = True
    output_child.extend(output_final)
    require(len(output_child) <= 65536, "the probe went over the limit of output")
    spoken_text = output_child.decode("utf-8", errors="replace")
    stage(spoken_text.rstrip())
    require(
        child.returncode == source_code,
        f"the probe ended with code {child.returncode}, expected {source_code}",
    )
    if indicator is not None:
        require(
            indicator in spoken_text.splitlines(), f"the final marker is missing: {indicator!r}"
        )


def open_gate(file_path: Path) -> None:
    with file_path.open("x", encoding="utf-8"):
        pass


def check_locks() -> None:
    # order: no lock keys, uppercase, both and numeric. The lock symbols are injected only into the
    # already validated private session; their bits are not assumed.
    transitions = (None, 0xFFE5, 0xFF7F, 0xFFE5)
    for item_index, lockout in enumerate(transitions):
        if lockout is not None:
            keystroke(lockout)
        keystroke(97)
        wait_marker(child, f"aprendido {item_index}".encode())
    keystroke(0xFF7F)  # leaves both locks off before the second phase.
    wait_marker(child, b"capturas preparadas")
    require(child.poll() is None, "the probe ended before the grabs were tested")
    wait_text("aAAa")
    require(rpc_gtk("Prepare") == (), "Prepare of GTK did not give an empty answer")
    wait_text("")

    for item_index, lockout in enumerate(transitions):
        if lockout is not None:
            keystroke(lockout)
        keystroke(97)
        wait_marker(child, f"capturada {item_index}".encode())
        require(child.poll() is None, "the probe ended while the grabs were checked")
        wait_text("")
    keystroke(0xFF7F)
    keystroke(98)
    wait_text("b")
    open_gate(path_shutdown)
    collect_child(indicator="bloqueos cerrados")
    wait_name_free()
    pause(0.05)  # the close is processed asynchronously; this does not measure latency.
    keystroke(97)
    wait_text("ba")
    stage("grab and release checked in four states of the locks")


def check_grouping() -> None:
    # the helper initially captures a; after the gate, the coalescer must apply only b.
    keystroke(97)
    wait_marker(child, b"inicial a")
    keystroke(98)
    wait_marker(child, b"inicial b")
    require(child.poll() is None, "the probe ended before the first grab was checked")
    wait_text("b")

    open_gate(path_reconfigure)
    wait_marker(child, b"reconfigurado b")
    require(child.poll() is None, "the probe ended after the first change of settings")
    require(rpc_gtk("Prepare") == (), "Prepare of GTK did not give an empty answer")
    wait_text("")

    keystroke(97)
    wait_marker(child, b"nueva a")
    keystroke(98)
    wait_marker(child, b"nueva b")
    require(child.poll() is None, "the probe ended before the new grab was checked")
    wait_text("a")

    wait_marker(child, b"muchas actualizaciones confirmadas")
    require(child.poll() is None, "the probe ended before the close was allowed")
    wait_text("a")
    open_gate(path_shutdown)
    collect_child(indicator="agrupacion cerrada")
    wait_name_free()
    pause(0.05)  # asynchronous processing; the time does not measure latency.
    keystroke(98)
    wait_text("ab")
    stage("grouping, grab and release checked; no measurement of latency")


def check_virtual() -> None:
    if os.environ.get("BLINDTEXT_COMPROBAR_HILO_ENTRADA") == "1":
        check_idle_thread_input()
    # Insert and KP_Insert are aliases of the first bit; Caps_Lock uses the second.
    inject(0xFF63, True)
    wait_marker(child, b"insert abajo")
    inject(0xFF9E, True)
    wait_marker(child, b"numerico abajo")
    keystroke(97)
    wait_marker(child, b"a con ambos")

    inject(0xFF63, False)
    wait_marker(child, b"insert arriba")
    keystroke(97)
    wait_marker(child, b"a con numerico")
    inject(0xFF9E, False)
    wait_marker(child, b"numerico arriba")
    wait_text("")
    keystroke(97)
    wait_marker(child, b"a libre")
    wait_text("a")

    inject(0xFFE5, True)
    wait_marker(child, b"caps abajo")
    inject(0xFF63, True)
    wait_marker(child, b"ambos abajo")
    keystroke(97)
    wait_marker(child, b"a con caps")
    inject(0xFFE5, False)
    wait_marker(child, b"caps arriba")
    inject(0xFF63, False)
    wait_marker(child, b"todos arriba")
    wait_text("a")
    keystroke(98)
    wait_marker(child, b"b libre")
    wait_text("ab")

    open_gate(path_shutdown)
    collect_child(indicator="virtuales cerrados")
    wait_name_free()
    stage("virtual modifiers and release checked; no measurement of latency")


def check_repetition() -> None:
    if os.environ.get("BLINDTEXT_COMPROBAR_HILO_ENTRADA") == "1":
        check_idle_thread_input()
    inject(0xFF63, True)
    wait_marker(child, b"insert abajo")
    inject(97, True)
    wait_marker(child, b"a inicial")
    wait_marker(child, b"repeticion capturada")
    wait_text("")
    inject(97, False)
    wait_marker(child, b"a arriba")
    inject(0xFF63, False)
    wait_marker(child, b"insert arriba")
    wait_text("")

    inject(98, True)
    wait_marker(child, b"b inicial")
    if os.environ.get("BLINDTEXT_REPETICION_LOCAL") == "1":
        wait_marker(child, b"b libre preparada")
        limit_b = min(limit_total, time.monotonic() + 3.0)
        while time.monotonic() < limit_b:
            active_state, spoken_text = state_gtk()
            require(
                active_state and all(letter == "b" for letter in spoken_text),
                "unexpected free text",
            )
            if len(spoken_text) >= 2:
                break
            pause(0.02)
        else:
            raise RuntimeError("GTK did not repeat the held b")
    else:
        wait_marker(child, b"repeticion libre")
    inject(98, False)
    wait_marker(child, b"b libre")
    # The amount depends on the compositor; require real repetition and that it stops on release.
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    previous = None
    steady_states = 0
    while time.monotonic() < upper_bound:
        active_state, spoken_text = state_gtk()
        require(
            active_state and all(letter == "b" for letter in spoken_text),
            f"GTK got unexpected text during the repetition: {spoken_text!r}",
        )
        steady_states = steady_states + 1 if spoken_text == previous else 0
        if len(spoken_text) >= 2 and steady_states >= 4:
            stage(f"GTK repetition checked, and it stopped at the release: {spoken_text!r}")
            break
        previous = spoken_text
        pause(0.05)
    else:
        raise RuntimeError("GTK did not repeat b, or the repetition did not end at the release")
    open_gate(path_shutdown)
    collect_child(indicator="repeticion cerrada")
    wait_name_free()
    stage("grabbed and free repetition checked; no measurement of latency")


def check_learning_watchdog() -> None:
    wait_marker(child, b"aprendizaje watchdog esperando")
    pause(3.0)
    wait_name_free(require_child_live=True)
    keystroke(97)
    wait_text("a")
    open_gate(path_gate)
    wait_marker(child, b"aprendizaje watchdog confirmado")
    open_gate(path_shutdown)
    collect_child(indicator="aprendizaje cerrado")
    stage("learning: the guard released the grab before the getter was allowed; GTK gets a")


def check_learning() -> None:
    final = os.environ.get("BLINDTEXT_APRENDIZAJE_FINAL", "")
    require(final in ("", "watchdog"), "unknown end of the learning")
    wait_marker(child, b"aprendizaje activo")
    if final == "watchdog":
        check_learning_watchdog()
        return
    for symbol, pressed_key, indicator in (
        (0xFF63, True, b"insert descrita"),
        (97, True, b"a descrita"),
        (97, False, b"a liberada"),
        (0xFF63, False, b"insert liberada"),
        (98, True, b"b descrita"),
        (98, False, b"b liberada"),
    ):
        inject(symbol, pressed_key)
        wait_marker(child, indicator)
    wait_text("")
    wait_marker(child, b"aprendizaje renovado")
    for symbol, pressed_key, indicator in (
        (0xFFE3, True, b"control descrito"),
        (0xFF1B, True, b"escape solicitada"),
        (0xFF1B, False, b"escape liberada"),
    ):
        inject(symbol, pressed_key)
        wait_marker(child, indicator)
    wait_marker(child, b"captura retenida")
    wait_text("")
    require(has_name(NAME_MONITOR), "Escape released the monitor while Control was held")
    inject(0xFFE3, False)
    wait_marker(child, b"control liberado")
    wait_marker(child, b"aprendizaje liberado")
    keystroke(98)
    wait_marker(child, b"b libre")
    wait_text("b")
    open_gate(path_shutdown)
    collect_child(indicator="aprendizaje cerrado")
    wait_name_free()
    keystroke(97)
    wait_text("ba")
    stage("learning: grab, descriptions with PCM, renewal and release checked")


def check_total() -> None:
    if mode_capture == "total-desbordar":
        keystroke(97)
        wait_name_free(require_child_live=True)
        wait_text("")
        keystroke(98)
        wait_text("b")
        require(
            child.poll() is None, "the probe ended before the reading of the overflow was allowed"
        )
        open_gate(path_gate)
        collect_child(indicator="total desbordada")
        stage("overflowed total grab checked")
        return

    keystroke(97)
    wait_marker(child, b"a total")
    keystroke(98)
    wait_marker(child, b"b total")
    require(child.poll() is None, "the probe ended before the total grab was complete")
    wait_text("")

    if mode_capture == "total-matar":
        child.kill()
        child.wait(timeout=min(2.0, max(0.001, limit_total - time.monotonic())))
        collect_child(source_code=-9)
        wait_name_free()
        pause(0.05)  # the close is processed asynchronously, and this does not measure latency.
        keystroke(97)
        wait_text("a")
        keystroke(98)
        wait_text("ab")
        stage("total grab released after SIGKILL")
        return

    open_gate(path_release)
    wait_marker(child, b"total liberada")
    keystroke(97)
    wait_marker(child, b"atajo vigente")
    keystroke(98)
    wait_marker(child, b"b libre")
    wait_text("b")

    open_gate(path_shutdown)
    collect_child(indicator="total cerrada")
    wait_name_free()
    pause(0.05)  # the close is processed asynchronously, and this does not measure latency.
    keystroke(97)
    wait_text("ba")
    stage("total grab closed; shortcut and release checked")


def check_double_touch() -> None:
    wait_delay_ms = threshold_repetition_ms
    require(
        wait_delay_ms is not None and wait_delay_ms > 0, "the private repetition delay is missing"
    )
    delay_s = wait_delay_ms / 1000.0
    stage(f"private delay read: {wait_delay_ms} ms; scenario {mode_capture}")
    keystroke(0xFF1B)  # Escape sets apart what came before this test.
    pause((wait_delay_ms + 150) / 1000.0)

    keystroke(0xFFE5)
    mark_touch = time.monotonic()
    wait_marker(child, b"caps 1")
    if mode_capture == "doble-rapido":
        goal_s = delay_s / 2
        margin_s = min(0.1, delay_s / 5)
        wait_s = goal_s - (time.monotonic() - mark_touch)
        if wait_s > 0:
            pause(wait_s)
        start_second = time.monotonic()
        keystroke(0xFFE5)
        interval_s = time.monotonic() - mark_touch
        require(
            interval_s <= goal_s + margin_s and interval_s < delay_s,
            "the second Caps went over the fast interval of the profile",
        )
        require(
            start_second - mark_touch < delay_s, "the second Caps was past the delay of the profile"
        )
        wait_marker(child, b"caps 2")
        letter_expected = "A"
    elif mode_capture == "doble-lento":
        pause((wait_delay_ms + 150) / 1000.0)
        keystroke(0xFFE5)
        wait_marker(child, b"caps 2")
        letter_expected = "a"
    else:
        letter_expected = "a"

    keystroke(97)
    wait_marker(child, b"letra recibida")
    require(child.poll() is None, "the probe ended before the gate to close was open")
    wait_text(letter_expected)
    open_gate(path_shutdown)
    collect_child(indicator="doble cerrado")
    wait_name_free()
    pause(0.05)  # the close is processed asynchronously, and this does not measure latency.

    if mode_capture == "doble-rapido":
        keystroke(0xFFE5)  # restores Caps when the monitor has already released the grab.
        keystroke(97)
        wait_text("Aa")
    else:
        keystroke(98)
        wait_text("ab")
    stage(f"{mode_capture}: double tap and close checked without changing the global profile")


def check_notice_fails() -> None:
    keystroke(97)
    collect_child(indicator="aviso fallido comprobado")
    wait_name_free()
    wait_text("a")
    keystroke(98)
    wait_text("ab")
    stage("failed notice, wake-up of epoll and GTK events checked")


def check_idle_thread_input() -> None:
    # Observes the thread's instantaneous state; it does not measure CPU use or latency.
    upper_bound = min(limit_total, time.monotonic() + 3.0)
    root = Path(f"/proc/{child.pid}/task")
    while time.monotonic() < upper_bound:
        require(child.poll() is None, "the owner ended before it was seen at rest")
        candidates = []
        try:
            for task in root.iterdir():
                try:
                    if (task / "comm").read_text().strip() == "hilo_entrada":
                        line_count = (task / "status").read_text().splitlines()
                        current_status = next(
                            text_line for text_line in line_count if text_line.startswith("State:")
                        )
                        candidates.append((task.name, current_status))
                except (FileNotFoundError, StopIteration):
                    continue
        except FileNotFoundError:
            raise RuntimeError("the process ended before /proc was read") from None
        if len(candidates) == 1 and candidates[0][1].split()[1] == "S":
            stage(f"hilo_entrada seen asleep: tid={candidates[0][0]}")
            return
        pause(0.02)
    raise RuntimeError("hilo_entrada was not seen in state S in time")


def check_cutoff() -> None:
    if os.environ.get("BLINDTEXT_COMPROBAR_HILO_ENTRADA") == "1":
        check_idle_thread_input()
    keycaps = (97, 0xFFE3, 0xFFE4, 98)
    for index_key, symbol in enumerate(keycaps):
        index_pressed = index_key * 2
        inject(symbol, True)
        wait_marker(child, f"evento {index_pressed}".encode())
        index_released = index_pressed + 1
        inject(symbol, False)
        wait_marker(child, f"evento {index_released}".encode())

    wait_text("ab")
    require(child.poll() is None, "the probe ended before the requested close")
    open_gate(path_shutdown)
    collect_child(indicator="corte cerrado")
    wait_name_free()
    stage(f"{mode_capture}: passive events, cut policy and close checked")


try:
    stage(f"private runtime checked: {runtime}")
    stage(f"Gio connection of the session created; global time limit {timeout_total:g} s")
    pause(2)
    asset_owner = rpc(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetNameOwner",
        GLib.Variant("(s)", (object_name,)),
    ).unpack()[0]
    require(
        type(asset_owner) is str and asset_owner.startswith(":"),
        "RemoteDesktop has no unique name",
    )
    stage(f"owner of RemoteDesktop: {asset_owner}")
    types = rpc(
        asset_owner,
        path_manager,
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", (object_name, "SupportedDeviceTypes")),
        maximum_ms=8000,
    ).unpack()[0]
    require(
        type(types) is int and types & 1 != 0, "RemoteDesktop does not announce a virtual keyboard"
    )
    path_session = rpc(
        asset_owner,
        path_manager,
        object_name,
        "CreateSession",
        GLib.Variant("()", ()),
        maximum_ms=8000,
    ).unpack()[0]
    require(
        type(path_session) is str and path_session.startswith("/"), "invalid path of the session"
    )
    stage(f"RemoteDesktop session created: {path_session}")
    rpc(asset_owner, path_session, object_name + ".Session", "Start")
    if mode_capture:
        require(
            not path_gate.exists()
            and not path_shutdown.exists()
            and not path_reconfigure.exists()
            and not path_release.exists(),
            "a gate of the test is already there",
        )
        prepare_gui()
    child = subprocess.Popen(
        [str(path_probe)],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        close_fds=True,
        env=os.environ.copy(),
    )
    stage(f"Rust probe started, pid={child.pid}; grab={mode_capture or 'no'}")
    wait_marker(child, b"preparado")
    if mode_overflow or mode_capture:
        require(not path_gate.exists(), "the gate of the reading is already in the runtime")
        require(has_name(NAME_MONITOR), "the probe did not claim the name of the monitor")
        stage("name of the monitor claimed before injecting")
    if mode_capture:
        require(state_gtk() == (True, ""), "GTK lost the focus or got text before the test")
    if mode_capture not in (
        "bloqueos",
        "agrupacion",
        "virtuales",
        "repeticion",
        "total-cierre",
        "total-matar",
        "total-desbordar",
        "doble-simple",
        "doble-rapido",
        "doble-lento",
        "corte-todas",
        "corte-control",
        "aviso-falla",
        "aprendizaje",
    ):
        keystroke(97)
    if mode_capture == "aprendizaje":
        check_learning()
    elif mode_capture.startswith("doble-"):
        check_double_touch()
    elif mode_capture in ("corte-todas", "corte-control"):
        check_cutoff()
    elif mode_capture.startswith("total-"):
        check_total()
    elif mode_capture == "bloqueos":
        check_locks()
    elif mode_capture == "agrupacion":
        check_grouping()
    elif mode_capture == "virtuales":
        check_virtual()
    elif mode_capture == "repeticion":
        check_repetition()
    elif mode_capture == "aviso-falla":
        check_notice_fails()
    elif mode_capture in ("cierre", "matar"):
        wait_marker(child, b"a recibida")
        keystroke(98)
        wait_marker(child, b"b recibida")
        require(child.poll() is None, "the probe ended before the requested close")
        wait_text("b")  # also refuses 'ab': the first a had to be grabbed.
        if mode_capture == "cierre":
            open_gate(path_shutdown)
            collect_child(indicator="capturas cerradas")
        else:
            child.kill()
            child.wait(timeout=min(2.0, max(0.001, limit_total - time.monotonic())))
            collect_child(source_code=-9)
            stage("intended SIGKILL checked")
        wait_name_free()
        pause(0.05)  # margin for asynchronous processing; it does not measure latency.
        keystroke(97)
        wait_text("ba")
        stage(f"grab and release checked: {mode_capture}")
    elif mode_overflow or mode_capture == "desbordar":
        wait_name_free(require_child_live=True)
        if mode_capture:
            wait_text("")
            pause(0.05)
            keystroke(97)
            wait_text("a")
            require(child.poll() is None, "the probe ended before the reading was allowed")
        open_gate(path_gate)
        stage("name released before the reading was allowed")
        collect_child(indicator="desbordamiento comprobado")
        stage("overflow checked; kind: integration test")
    else:
        collect_child()
        stage("delivery checked; kind: integration test")
except BaseException as error:
    failure_main = error
    raise
finally:
    errors_cleanup = []
    # all keys are released before Stop, even Alt if the focus correction failed.
    if path_session is not None:
        for symbol in tuple(keys_pressed):
            try:
                inject(symbol, False, cleaning=True)
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                errors_cleanup.append(f"release {symbol}: {error!r}")
    if child is not None and child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=2)
        except subprocess.TimeoutExpired:
            child.kill()
            try:
                child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                errors_cleanup.append("the probe did not end after terminate+kill")
    if child is not None and child.stdout is not None:
        if not output_collection:
            try:
                output_final, _ = child.communicate(timeout=1)
                output_child.extend(output_final)
                output_collection = True
            except subprocess.TimeoutExpired:
                errors_cleanup.append("stdout could not be collected in 1 s")
            if output_child:
                stage("--- diagnostic output of the Rust probe ---")
                print(output_child.decode("utf-8", errors="replace"), end="", flush=True)
        child.stdout.close()
    if gui is not None:
        if gui.poll() is not None:
            errors_cleanup.append(f"GTK ended without Exit, code {gui.returncode}")
        else:
            try:
                require(
                    rpc_gtk("Exit", cleaning=True) == (), "Exit of GTK did not give an empty answer"
                )
                require(gui.wait(timeout=2) == 0, "GTK ended with an error after Exit")
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                errors_cleanup.append(f"Exit of GTK: {error!r}")
                stage(f"GTK did not answer to Exit: {error!r}")
                gui.terminate()
                try:
                    gui.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    gui.kill()
                    try:
                        gui.wait(timeout=2)
                    except subprocess.TimeoutExpired:
                        errors_cleanup.append("GTK did not end after terminate+kill")
    if record_gui is not None:
        try:
            record_gui.close()
            if failure_main is not None:
                stage("--- private log of GTK ---")
                print(path_record_gui.read_text(errors="replace")[:65536], end="", flush=True)
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            errors_cleanup.append(f"log of GTK: {error!r}")
        finally:
            try:
                path_record_gui.unlink(missing_ok=True)
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                errors_cleanup.append(f"deleting the log of GTK: {error!r}")
    if path_session is not None:
        try:
            rpc(asset_owner, path_session, object_name + ".Session", "Stop", cleaning=True)
            stage("RemoteDesktop session closed with Stop")
        except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
            errors_cleanup.append(f"Stop of RemoteDesktop: {error!r}")
    for error in errors_cleanup:
        stage(f"error of the cleanup: {error}")
    if errors_cleanup and failure_main is None:
        raise RuntimeError("; ".join(errors_cleanup))
