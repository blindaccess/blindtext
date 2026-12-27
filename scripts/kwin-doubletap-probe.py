#!/usr/bin/python3
"""doble toque y repetición con kwin y procesos privados; no es una medición de latencia."""
import os
import selectors
import stat
import subprocess
import sys
import time
from pathlib import Path

from gi.repository import Gio, GLib

NAME_GTK = 'org.blindtext.KeyboardTest'
PATH_GTK = '/org/blindtext/KeyboardTest'
NAME_MONITOR = 'org.gnome.Orca.KeyboardMonitor'
LIMIT = time.monotonic() + 35.0


def require(condition, correspondence):
    if not condition:
        raise RuntimeError(correspondence)


def deadline(greatest=3.0):
    remaining = min(greatest, LIMIT - time.monotonic())
    require(remaining > 0, 'se agotó el plazo global')
    return remaining


def pause(seconds):
    require(seconds < deadline(35), 'pausa fuera del plazo global')
    time.sleep(seconds)


class Lines:
    def __init__(self, procedure, accessible_label):
        self.procedure = procedure
        self.accessible_label = accessible_label
        self.pending = bytearray()
        self.total = 0
        os.set_blocking(procedure.stdout.fileno(), False)

    def read_from(self, greatest=7.0):
        upper_bound = time.monotonic() + deadline(greatest)
        with selectors.DefaultSelector() as selector:
            selector.register(self.procedure.stdout, selectors.EVENT_READ)
            while True:
                if b'\n' in self.pending:
                    text_line, _, remainder = self.pending.partition(b'\n')
                    self.pending[:] = remainder
                    spoken_text = text_line.decode('utf-8', errors='strict').strip()
                    print(f'{self.accessible_label}: {spoken_text}', flush=True)
                    return spoken_text
                remaining = upper_bound - time.monotonic()
                require(remaining > 0, f'venció lectura de {self.accessible_label}')
                require(selector.select(remaining), f'sin respuesta de {self.accessible_label}')
                block_segment = os.read(self.procedure.stdout.fileno(), 4096)
                require(block_segment, f'{self.accessible_label} cerró stdout, código {self.procedure.poll()}')
                self.total += len(block_segment)
                require(self.total <= 65536, f'salida excesiva de {self.accessible_label}')
                self.pending.extend(block_segment)

    def indicator(self, anticipated):
        upper_bound = time.monotonic() + deadline(7.0)
        while self.read_from(max(0.001, upper_bound - time.monotonic())) != anticipated:
            require(time.monotonic() < upper_bound, f'falta marcador {anticipated}')


def runnable(variable):
    file_path = Path(os.environ.get(variable, ''))
    require(file_path.is_absolute() and file_path.is_file() and os.access(file_path, os.X_OK),
           f'{variable} debe ser ruta absoluta ejecutable')
    return file_path


def validate_environment():
    runtime = Path(os.environ.get('XDG_RUNTIME_DIR', ''))
    require(runtime.is_absolute() and runtime.name == 'runtime'
           and runtime.parent.name.startswith('blindtext-sesion-monitor-teclado.')
           and runtime.is_dir(), 'runtime privado de monitor-teclado requerido')
    require(bool(os.environ.get('DBUS_SESSION_BUS_ADDRESS')), 'falta bus privado')
    require(not os.environ.get('WAYLAND_SOCKET'), 'WAYLAND_SOCKET heredado no permitido')
    socket = runtime / 'blindtext-kwin'
    require(stat.S_ISSOCK(socket.stat().st_mode), 'falta socket kwin privado')
    require(os.environ.get('WAYLAND_DISPLAY') in ('blindtext-kwin', str(socket)),
           'WAYLAND_DISPLAY debe apuntar al socket kwin privado')
    operation_mode = os.environ.get('BLINDTEXT_PRUEBA_CAPTURA', '')
    require(operation_mode in ('doble-simple', 'doble-rapido', 'doble-lento', 'repeticion'), 'escenario inválido')
    gtk = Path(os.environ.get('BLINDTEXT_GTK_HELPER',
                             str(Path(__file__).resolve().with_name('probe-gtk-keyboard.py'))))
    require(gtk.is_absolute() and gtk.is_file(), 'falta helper gtk existente')
    require(not (runtime / 'permitir-cierre').exists(), 'ya existe compuerta de cierre')
    return runtime, socket, operation_mode, gtk


def halt(procedure, object_name):
    if procedure is None:
        return
    if procedure.poll() is None:
        procedure.terminate()
        try:
            procedure.wait(timeout=2)
        except subprocess.TimeoutExpired:
            procedure.kill()
            procedure.wait(timeout=2)
    print(f'{object_name}: recogido código {procedure.returncode}', flush=True)


def main():
    runtime, socket, operation_mode, gtk = validate_environment()
    probe = runnable('BLINDTEXT_SONDA_EVENTOS')
    injector = runnable('BLINDTEXT_INYECTOR_KWIN')
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    helper = gui = child = None
    log_gui = None
    pressed_keys = set()
    failure = None

    def rpc(destination, file_path, interface, method, parameters=None):
        return bus.call_sync(destination, file_path, interface, method, parameters, None,
                             Gio.DBusCallFlags.NONE, int(deadline() * 1000), None).unpack()

    def has_name(object_name):
        outcome = rpc('org.freedesktop.DBus', '/org/freedesktop/DBus',
                        'org.freedesktop.DBus', 'NameHasOwner', GLib.Variant('(s)', (object_name,)))
        require(len(outcome) == 1 and type(outcome[0]) is bool, 'respuesta NameHasOwner inválida')
        return outcome[0]

    def rpc_gtk(method):
        return rpc(NAME_GTK, PATH_GTK, NAME_GTK, method)

    def wait_text(anticipated):
        upper_bound = time.monotonic() + deadline()
        steady_state = None
        while time.monotonic() < upper_bound:
            require(gui.poll() is None, 'gtk terminó durante la prueba')
            active_state, spoken_text = rpc_gtk('State')
            require(active_state, 'gtk perdió el foco')
            require(anticipated.startswith(spoken_text), f'texto gtk inesperado: {spoken_text!r}, esperado {anticipated!r}')
            if spoken_text == anticipated:
                steady_state = steady_state or time.monotonic()
                if time.monotonic() - steady_state >= 0.05:
                    print(f'gtk comprobado: {spoken_text!r}', flush=True)
                    return
            else:
                steady_state = None
            pause(0.01)
        raise RuntimeError(f'gtk no recibió {anticipated!r}')

    def wait_repetition_gtk():
        upper_bound = time.monotonic() + deadline(3.0)
        while time.monotonic() < upper_bound:
            active_state, spoken_text = rpc_gtk('State')
            require(active_state and all(letter == 'b' for letter in spoken_text),
                   f'gtk recibió texto ajeno a la repetición libre: {spoken_text!r}')
            if len(spoken_text) >= 2:
                return
            pause(0.01)
        raise RuntimeError('gtk no repitió b mientras estaba retenida')

    def check_repetition_free():
        # Let the already-sent events drain before the keyup and observe for longer than
        # RepeatDelay: a repeat that is still active cannot hide.
        pause(0.05)
        active_state, anticipated = rpc_gtk('State')
        require(active_state, 'gtk perdió el foco al soltar b')
        require(len(anticipated) >= 2 and set(anticipated) == {'b'},
               f'gtk debe recibir solo b repetida al menos dos veces: {anticipated!r}')
        upper_bound = time.monotonic() + deadline(0.65)
        while time.monotonic() < upper_bound:
            require(gui.poll() is None, 'gtk terminó durante la prueba')
            active_state, spoken_text = rpc_gtk('State')
            require(active_state and spoken_text == anticipated,
                   f'gtk cambió tras soltar b: {spoken_text!r}, esperado {anticipated!r}')
            pause(0.01)
        print(f'gtk repetición libre y estable: {anticipated!r}', flush=True)

    def inject(source_code, current_status):
        require(helper.poll() is None, 'inyector terminó')
        if current_status:
            pressed_keys.add(source_code)
        helper.stdin.write(f'{source_code} {current_status}\n'.encode())
        helper.stdin.flush()
        require(lines_helper.read_from() == f'inyectado {source_code} {current_status}', 'ack de inyección inesperado')
        if not current_status:
            pressed_keys.discard(source_code)

    def keystroke(source_code):
        inject(source_code, 1)
        inject(source_code, 0)

    try:
        limit_manager = time.monotonic() + deadline(5)
        while not has_name('org.freedesktop.a11y.Manager'):
            require(time.monotonic() < limit_manager, 'kwin no publicó manager accesible')
            pause(0.02)
        def asset_owner(object_name):
            return rpc('org.freedesktop.DBus', '/org/freedesktop/DBus',
                       'org.freedesktop.DBus', 'GetNameOwner', GLib.Variant('(s)', (object_name,)))[0]
        manager = asset_owner('org.freedesktop.a11y.Manager')
        require(manager == asset_owner('org.kde.KWin'), 'manager no pertenece al compositor privado')
        pid = rpc('org.freedesktop.DBus', '/org/freedesktop/DBus',
                  'org.freedesktop.DBus', 'GetConnectionUnixProcessID', GLib.Variant('(s)', (manager,)))[0]
        require(pid == int(os.environ['BLINDTEXT_KWIN_PID']), 'pid del manager no coincide con kwin propio')
        print(f'manager privado verificado: {manager}, pid {pid}', flush=True)
        require(not has_name(NAME_MONITOR), 'el nombre del monitor ya está ocupado')
        helper = subprocess.Popen([str(injector), str(socket)], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=None, close_fds=True)
        lines_helper = Lines(helper, 'inyector')
        require(lines_helper.read_from() == 'preparado retardo 500 tasa 25',
               'repeat_info no coincide con configuración privada 500/25')
        log_gui = (runtime / 'sonda-gtk-kwin.log').open('xb')
        gui = subprocess.Popen(['/usr/bin/python3', str(gtk)], stdin=subprocess.DEVNULL,
                               stdout=log_gui, stderr=subprocess.STDOUT, close_fds=True)
        limit_gui = time.monotonic() + deadline(5)
        while not has_name(NAME_GTK):
            require(gui.poll() is None and time.monotonic() < limit_gui, 'gtk no publicó su nombre')
            pause(0.02)
        # the Gtk.Application name may be published before its control object.
        while True:
            try:
                require(rpc_gtk('Prepare') == (), 'respuesta Preparar inválida')
                break
            except GLib.Error as error:
                require(Gio.DBusError.get_remote_error(error) in (
                    'org.freedesktop.DBus.Error.UnknownObject',
                    'org.freedesktop.DBus.Error.UnknownMethod',
                ) and time.monotonic() < limit_gui, 'gtk no preparó su objeto')
                pause(0.02)
        # the control object may be ready before the window's first map.
        limit_focus = time.monotonic() + deadline(5)
        while True:
            require(gui.poll() is None, 'gtk terminó antes de obtener foco')
            active_state, spoken_text = rpc_gtk('State')
            require(spoken_text == '', 'gtk arrancó con texto inesperado')
            if active_state:
                break
            require(time.monotonic() < limit_focus, 'gtk no obtuvo foco inicial')
            pause(0.02)
        wait_text('')
        keystroke(30)
        wait_text('a')
        require(rpc_gtk('Prepare') == (), 'respuesta Preparar inválida')
        wait_text('')

        child = subprocess.Popen([str(probe)], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, close_fds=True)
        lines_child = Lines(child, 'rust')
        lines_child.indicator('preparado')
        require(has_name(NAME_MONITOR), 'rust no reclamó el nombre del monitor')
        if operation_mode == 'repeticion':
            # A single keydown per key: repeats come from the compositor.
            inject(110, 1)
            lines_child.indicator('insert abajo')
            inject(30, 1)
            lines_child.indicator('a inicial')
            lines_child.indicator('repeticion capturada')
            inject(30, 0)
            lines_child.indicator('a arriba')
            inject(110, 0)
            lines_child.indicator('insert arriba')
            wait_text('')
            inject(48, 1)
            lines_child.indicator('b inicial')
            if os.environ.get('BLINDTEXT_REPETICION_LOCAL') == '1':
                lines_child.indicator('b libre preparada')
                wait_repetition_gtk()
            else:
                lines_child.indicator('repeticion libre')
            inject(48, 0)
            lines_child.indicator('b libre')
            check_repetition_free()
            marker_shutdown = 'repeticion cerrada'
        else:
            keystroke(1)
            pause(0.65)
            keystroke(58)
            first_element = time.monotonic()
            lines_child.indicator('caps 1')
            if operation_mode == 'doble-rapido':
                remaining = 0.25 - (time.monotonic() - first_element)
                if remaining > 0:
                    pause(remaining)
                keystroke(58)
                interval = time.monotonic() - first_element
                require(interval < 0.35, f'intervalo rápido fuera de margen: {interval:.3f}')
                print(f'intervalo rápido observado {interval:.3f} s; no mide latencia', flush=True)
            elif operation_mode == 'doble-lento':
                pause(0.65)
                keystroke(58)
                lines_child.indicator('caps 2')
            keystroke(30)
            lines_child.indicator('letra recibida')
            anticipated = 'A' if operation_mode == 'doble-rapido' else 'a'
            wait_text(anticipated)
            marker_shutdown = 'doble cerrado'
        require(child.poll() is None, 'rust terminó antes de permitir cierre')
        (runtime / 'permitir-cierre').touch(exist_ok=False)
        lines_child.indicator(marker_shutdown)
        require(child.wait(timeout=deadline()) == 0, 'rust terminó con error')
        require(not has_name(NAME_MONITOR), 'el monitor no liberó su nombre al cerrar')
        if operation_mode != 'repeticion':
            pause(0.05)
            keystroke(58)
            keystroke(30)
            wait_text(anticipated + ('a' if anticipated == 'A' else 'A'))
        require(rpc_gtk('Exit') == (), 'respuesta Salir inválida')
        require(gui.wait(timeout=deadline()) == 0, 'gtk terminó con error')
        print(f'{operation_mode}: eventos crudos/virtuales, GTK y cierre comprobados; sin medición de latencia',
              flush=True)
    except BaseException as error:
        failure = error
        raise
    finally:
        faults = []
        if helper is not None and helper.poll() is None:
            for source_code in tuple(pressed_keys):
                try:
                    helper.stdin.write(f'{source_code} 0\n'.encode())
                    helper.stdin.flush()
                except (OSError, BrokenPipeError) as error:
                    faults.append(f'liberar tecla {source_code}: {error}')
        for procedure, object_name in ((child, 'rust'), (gui, 'gtk'), (helper, 'inyector')):
            try:
                halt(procedure, object_name)
            except (OSError, subprocess.TimeoutExpired) as error:
                faults.append(f'limpieza {object_name}: {error}')
            if procedure is not None:
                for audio_channel in (procedure.stdin, procedure.stdout):
                    if audio_channel is not None:
                        audio_channel.close()
        if log_gui is not None:
            log_gui.close()
            if failure is not None:
                print((runtime / 'sonda-gtk-kwin.log').read_text(errors='replace')[:65536], flush=True)
        if faults:
            print('\n'.join(faults), file=sys.stderr, flush=True)
            if failure is None:
                raise RuntimeError('falló limpieza de procesos propios')


if __name__ == '__main__':
    main()
