#!/usr/bin/env python3
"""seguimiento con wireplumber real; sólo modifica el servidor privado del ensayo."""
import json
import os
import re
import selectors
import signal
import subprocess
import sys
import time
from pathlib import Path

from pcm_tracking import MAX_BYTES, analyze_pcm


def require(condition, correspondence):
    if not condition:
        raise RuntimeError(correspondence)


class Trial:
    def __init__(self, binary, destination):
        self.binary, self.destination = binary, destination
        self.upper_bound = time.monotonic() + 45
        self.processes, self.files, self.grabs = [], [], []
        self.child = None
        self.pending = bytearray()
        self.selector = selectors.DefaultSelector()
        self.serial = None
        self.records = []

    def remaining(self, greatest=3):
        input_value = min(greatest, self.upper_bound - time.monotonic())
        require(input_value > 0, 'venció el plazo global de seguimiento')
        return input_value

    def reader_command(self, call_arguments):
        p = subprocess.run(call_arguments, capture_output=True, timeout=self.remaining())
        require(p.returncode == 0, f'falló {call_arguments[0]}: {p.stderr.decode(errors="replace")}')
        require(len(p.stdout) <= 4 * 1024 * 1024, 'respuesta excesiva')
        return p.stdout

    def objects(self):
        data = json.loads(self.reader_command(['pw-dump']))
        require(isinstance(data, list), 'grafo inválido')
        return data

    def wait_until_ready(self, search_query, seconds=6):
        upper_bound = time.monotonic() + self.remaining(seconds)
        while time.monotonic() < upper_bound:
            for p in self.processes:
                require(p.poll() is None, f'proceso de ensayo terminó: {p.args}')
            outcome = search_query()
            if outcome:
                return outcome
            time.sleep(min(.05, self.remaining(.05)))
        raise RuntimeError('sin progreso dentro del plazo de seguimiento')

    def fire(self, call_arguments, object_name, stdin=None):
        log = open(self.destination / object_name, 'xb')
        self.files.append(log)
        p = subprocess.Popen(call_arguments, stdin=stdin or subprocess.DEVNULL,
                             stdout=log, stderr=log)
        self.processes.append(p)
        return p

    @staticmethod
    def props(accessible_object):
        return accessible_object.get('info', {}).get('props', {})

    def node(self, object_name, data=None):
        located_state = [o for o in (self.objects() if data is None else data)
                       if o.get('type') == 'PipeWire:Interface:Node'
                       and self.props(o).get('node.name') == object_name]
        require(len(located_state) <= 1, 'nombre de nodo ambiguo')
        return located_state[0] if located_state else None

    def configured_default(self, object_name):
        for o in self.objects():
            if o.get('type') != 'PipeWire:Interface:Metadata' or o.get('props', {}).get('metadata.name') != 'default':
                continue
            for registration in o.get('metadata', []):
                if registration.get('subject') == 0 and registration.get('key') == 'default.audio.sink':
                    input_value = registration.get('value')
                    if isinstance(input_value, str):
                        input_value = json.loads(input_value)
                    return isinstance(input_value, dict) and input_value.get('name') == object_name
        return False

    def set_default(self, node):
        self.reader_command(['wpctl', 'set-default', str(node['id'])])
        self.wait_until_ready(lambda: self.configured_default(self.props(node)['node.name']))

    def capture_record(self, node, object_name):
        serial = str(self.props(node)['object.serial'])
        file_item = self.destination / (object_name + '.f32')
        log = open(self.destination / (object_name + '.log'), 'xb')
        pcm = open(file_item, 'xb')
        self.files.extend([log, pcm])
        p = subprocess.Popen(['pw-cat', '--record', '--raw', '--format', 'f32', '--rate', '48000',
                              '--channels', '2', '--channel-map', 'FL,FR', '--latency', '128',
                              '--target', serial, '--properties',
                              f'{{ node.name=blindtext.captura.{object_name} stream.capture.sink=true node.passive=true }}', '-'],
                             stdin=subprocess.DEVNULL, stdout=pcm, stderr=log)
        self.processes.append(p)
        capture = dict(proceso=p, archivo=file_item, nombre=object_name)
        self.grabs.append(capture)
        return capture

    def halt(self, p):
        if p.poll() is None:
            p.terminate()
            try:
                p.wait(timeout=2)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait(timeout=2)
        if p in self.processes:
            self.processes.remove(p)

    def read_pcm(self, capture, final=False):
        extent = capture['archivo'].stat().st_size
        require(extent <= MAX_BYTES, 'captura pcm excesiva')
        with capture['archivo'].open('rb') as file_item:
            data = file_item.read(MAX_BYTES + 1)
        require(len(data) <= MAX_BYTES, 'captura pcm excesiva')
        if not final:
            data = data[:len(data) // 8 * 8]
        return data

    def pcm_phase(self, capture, phase, final=False):
        data = self.read_pcm(capture, final)
        if not data and not final:
            return 0
        return analyze_pcm(data, phase, final=final)

    def get_line(self):
        while b'\n' not in self.pending:
            require(len(self.pending) <= 4096, 'línea rust excesiva')
            require(self.selector.select(self.remaining(12)), 'venció espera de rust')
            block_segment = os.read(self.child.stdout.fileno(), 4096)
            require(block_segment, 'rust terminó sin completar protocolo')
            self.pending.extend(block_segment)
        text_line, _, remainder = self.pending.partition(b'\n')
        self.pending = bytearray(remainder)
        spoken_text = text_line.decode('ascii')
        self.records.append(spoken_text)
        print(spoken_text, flush=True)
        return spoken_text

    def order(self, spoken_text):
        self.child.stdin.write((spoken_text + '\n').encode('ascii'))
        self.child.stdin.flush()
        return self.get_line()

    def confirm_phase(self, number):
        match_result = re.fullmatch(r'fase (\d+) callbacks (\d+) total (\d+)',
                                   self.order(f'fase{number}'))
        require(match_result is not None and int(match_result[1]) == number
               and int(match_result[2]) >= 4 and int(match_result[3]) >= int(match_result[2]),
               'confirmación de fase inválida')

    def graph_destination(self, object_name, stage):
        data = self.objects()
        source_object = self.node('blindtext', data)
        sink = self.node(object_name, data)
        if not source_object or not sink:
            return False
        props = self.props(source_object)
        clients = {o['id']: self.props(o) for o in data if o.get('type') == 'PipeWire:Interface:Client'}
        client = clients.get(props.get('client.id'), {})
        require(int(client.get('pipewire.sec.pid', -1)) == self.child.pid, 'pid del stream no coincide')
        require(props.get('node.autoconnect') is True, 'autoconnect ausente')
        require(not props.get('target.object') and not props.get('node.dont-reconnect'), 'stream fijado a destino')
        serial = props['object.serial']
        if self.serial is None:
            self.serial = serial
        require(self.serial == serial, 'el stream cambió de identidad')
        links = [o for o in data if o.get('type') == 'PipeWire:Interface:Link'
                   and o.get('info', {}).get('output-node-id') == source_object['id']]
        if len(links) != 2 or any(o['info'].get('input-node-id') != sink['id']
                                   or o['info'].get('state') != 'active' for o in links):
            return False
        self.destination.joinpath(stage + '-grafo.json').write_text(json.dumps(data))
        return dict(fuente=source_object['id'], serial=serial, sumidero=sink['id'], pid=self.child.pid)

    def execute(self):
        self.fire(['/usr/bin/wireplumber', '-p', 'policy'], 'wireplumber.log')
        a = self.wait_until_ready(lambda: self.node('blindtext.audio.nulo'))
        self.wait_until_ready(lambda: self.configured_default('blindtext.audio.nulo'))
        self.reader_command(['pw-cli', 'create-node', 'adapter', '{ factory.name=support.null-audio-sink '
                      'node.name=blindtext.cambio.b media.class=Audio/Sink object.linger=true audio.position=[ FL FR ] }'])
        b = self.wait_until_ready(lambda: self.node('blindtext.cambio.b'))
        self.set_default(a)
        for node in (a, b):
            self.reader_command(['wpctl', 'set-volume', str(node['id']), '1.0'])
        ca, cb = self.capture_record(a, 'a-inicial'), self.capture_record(b, 'b')
        log = open(self.destination / 'rust.stderr', 'xb')
        self.files.append(log)
        self.child = subprocess.Popen([self.binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log)
        self.processes.append(self.child)
        os.set_blocking(self.child.stdout.fileno(), False)
        self.selector.register(self.child.stdout, selectors.EVENT_READ)
        require(self.get_line() == f'preparada pid {self.child.pid}', 'pid o protocolo inicial incorrecto')
        stages = [self.wait_until_ready(lambda: self.graph_destination('blindtext.audio.nulo', 'fase1'))]
        self.confirm_phase(1)
        self.wait_until_ready(lambda: self.pcm_phase(ca, 1) >= 512)
        require(all(x == 0 for x in self.read_pcm(cb)), 'el sumidero no elegido recibió señal')
        self.set_default(b)
        stages.append(self.wait_until_ready(lambda: self.graph_destination('blindtext.cambio.b', 'fase2')))
        self.confirm_phase(2)
        self.wait_until_ready(lambda: self.pcm_phase(cb, 2) >= 512)
        self.halt(ca['proceso'])
        counts_to = self.pcm_phase(ca, 1, final=True)
        ca_final = self.capture_record(a, 'a-retorno')
        # only the active destination is removed. wireplumber must choose the remaining one.
        self.reader_command(['pw-cli', 'destroy', str(b['id'])])
        self.halt(cb['proceso'])
        counts_b = self.pcm_phase(cb, 2, final=True)
        self.wait_until_ready(lambda: not self.node('blindtext.cambio.b'))
        self.wait_until_ready(lambda: self.configured_default('blindtext.audio.nulo'))
        stages.append(self.wait_until_ready(lambda: self.graph_destination('blindtext.audio.nulo', 'fase3')))
        self.confirm_phase(3)
        self.wait_until_ready(lambda: self.pcm_phase(ca_final, 3) >= 512)
        self.halt(ca_final['proceso'])
        counts_final = self.pcm_phase(ca_final, 3, final=True)
        self.reader_command(['pw-cli', 'destroy', str(a['id'])])
        self.wait_until_ready(lambda: not self.node('blindtext.audio.nulo'))
        # real absence of outputs: the driver does not fabricate links or another stream.
        time.sleep(self.remaining(1))
        without_output = self.objects()
        require(not any(o.get('type') == 'PipeWire:Interface:Node'
                       and self.props(o).get('media.class') == 'Audio/Sink' for o in without_output),
               'quedó una salida en el ensayo de ausencia')
        self.destination.joinpath('sin-salidas-grafo.json').write_text(json.dumps(without_output))
        self.reader_command(['pw-cli', 'create-node', 'adapter', '{ factory.name=support.null-audio-sink '
                      'node.name=blindtext.cambio.c media.class=Audio/Sink object.linger=true audio.position=[ FL FR ] }'])
        c = self.wait_until_ready(lambda: self.node('blindtext.cambio.c'))
        self.reader_command(['wpctl', 'set-volume', str(c['id']), '1.0'])
        cc = self.capture_record(c, 'c-nueva')
        self.wait_until_ready(lambda: self.configured_default('blindtext.cambio.c'))
        stages.append(self.wait_until_ready(lambda: self.graph_destination('blindtext.cambio.c', 'fase4')))
        self.confirm_phase(4)
        self.wait_until_ready(lambda: self.pcm_phase(cc, 4) >= 512)
        close_out = self.order('cerrar')
        require(re.fullmatch(r'cerrada callbacks \d+ rust \d+ positivo [01] callbacks_completos 2', close_out), 'cierre incompleto')
        self.child.wait(timeout=self.remaining())
        require(self.child.returncode == 0, 'rust no cerró correctamente')
        self.processes.remove(self.child)
        self.halt(cc['proceso'])
        counts_new = self.pcm_phase(cc, 4, final=True)
        self.destination.joinpath('resultado.json').write_text(json.dumps(dict(
            etapas=stages, pcm=[counts_to, counts_b, counts_final, counts_new], protocolo=self.records)))
        print('seguimiento comprobado: default a, default b, retiro b y retorno a, ausencia y salida nueva; mismo stream', flush=True)

    def shut(self):
        for p in list(reversed(self.processes)):
            self.halt(p)
        self.selector.close()
        for f in self.files:
            f.close()
        if self.child:
            for f in (self.child.stdin, self.child.stdout):
                if f:
                    f.close()


def main():
    require(len(sys.argv) == 3, 'uso: pipewire-tracking-tests.py binario destino')
    runtime = Path(os.environ.get('XDG_RUNTIME_DIR', ''))
    require(runtime.is_absolute() and runtime.name == 'runtime'
           and runtime.parent.name.startswith('blindtext-sesion-audio.'), 'runtime no privado')
    require(bool(os.environ.get('DBUS_SESSION_BUS_ADDRESS')), 'bus no privado')
    destination = Path(sys.argv[2])
    require(destination.is_absolute() and not destination.exists(), 'el destino de evidencia debe estar libre y ser absoluto')
    destination.mkdir(mode=0o700)
    trial = Trial(sys.argv[1], destination)
    def event_signal(number, _frame):
        raise RuntimeError(f'ensayo interrumpido por señal {number}')
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, event_signal)
    try:
        trial.execute()
    finally:
        trial.shut()


if __name__ == '__main__':
    main()
