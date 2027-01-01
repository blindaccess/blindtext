#!/bin/sh
# runs an already compiled binary in a private pipewire without session manager.
set -eu

[ "$#" -eq 1 ] || {
  printf 'usage: scripts/pipewire-output-tests.sh /absolute/path/output_null\n' >&2
  exit 2
}
case "$1" in
  /*) ;;
  *) printf 'error: the absolute path of the program is needed\n' >&2; exit 2 ;;
esac
[ -f "$1" ] && [ -x "$1" ] || {
  printf 'error: the test program cannot be run\n' >&2
  exit 2
}
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
name_prefix=${BLINDTEXT_PIPEWIRE_PREFIX:-$HOME/.local/opt/blindtext-pipewire-1.6.11}
[ -d "$name_prefix/lib/spa-0.2" ] && [ -f "$name_prefix/share/pipewire/pipewire.conf" ] || {
  printf 'error: the private prefix of pipewire 1.6.11 is missing\n' >&2
  exit 2
}
temporary=$(mktemp -d "${TMPDIR:-/tmp}/blindtext-prueba-salida.XXXXXXXX")
trap 'rm -rf "$temporary"' 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
# the helper is copied next to the extracted driver so it does not depend on the cwd.
if [ "${BLINDTEXT_MEDIR_CONSUMO:-0}" = 1 ]; then
  [ -f "$root/scripts/proc_cpu.py" ] || {
    printf 'error: scripts/proc_cpu.py, which measures the consumption, is missing\n' >&2
    exit 2
  }
  cp "$root/scripts/proc_cpu.py" "$temporary/proc_cpu.py" || exit 2
fi
# the parser belongs to the same private temporary as the driver.
cat > "$temporary/stereo_parser.py" <<'PY_STEREO'
"""Strict parser of a little-endian float32 stereo PCM capture."""
import math
import struct

A, B = (0.0625, 0.125), (0.125, 0.0625)
MAX_FRAMES, MAX_ZEROS = 480000, 131072


def analyze_stereo(data: bytes, final: bool = True) -> tuple[int, int]:
    if len(data) % 8:
        raise ValueError("the length is not of whole stereo frames")
    if len(data) // 8 > MAX_FRAMES:
        raise ValueError("the capture is too long")
    phase, count_a, count_b, name_prefix, suffix = 0, 0, 0, 0, 0
    for couple in struct.iter_unpack("<ff", data):
        if not all(math.isfinite(x) for x in couple):
            raise ValueError("a sample is not finite")
        if couple == (0.0, 0.0):
            if phase == 0:
                name_prefix += 1
                if name_prefix > MAX_ZEROS:
                    raise ValueError("the prefix is too long")
            elif phase in (1, 2):
                phase, suffix = 3, 1
            else:
                suffix += 1
                if suffix > MAX_ZEROS:
                    raise ValueError("the suffix is too long")
            continue
        if phase == 0 and couple == A:
            phase, count_a = 1, 1
        elif phase == 1 and couple == A:
            count_a += 1
        elif phase == 1 and couple == B and count_a >= 512:
            phase, count_b = 2, 1
        elif phase == 2 and couple == B:
            count_b += 1
        else:
            raise ValueError("unexpected stereo sequence")
    if final and (phase not in (2, 3) or count_a < 512 or count_b < 512):
        raise ValueError("phases A/B are not complete")
    return count_a, count_b

PY_STEREO
# the launcher runs a child in the background: do not pass the program through stdin.
cat > "$temporary/verificar.py" <<'PY'
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import sys
import time

from stereo_parser import analyze_stereo, MAX_FRAMES
if os.environ.get('BLINDTEXT_MEDIR_CONSUMO') == '1':
    from proc_cpu import analyze_stat, delta_cpu, MAX_STAT_BYTES


def require(condition, correspondence):
    if not condition:
        raise RuntimeError(correspondence)


def interrupt(number, _frame):
    raise RuntimeError(f'the test got signal {number}')


for number in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
    signal.signal(number, interrupt)
runtime = Path(os.environ.get('XDG_RUNTIME_DIR', ''))
require(runtime.is_absolute() and runtime.name == 'runtime'
       and runtime.parent.name.startswith('blindtext-sesion-audio.'), 'the runtime is not private')
require(bool(os.environ.get('DBUS_SESSION_BUS_ADDRESS')), 'the private bus is missing')
require('PIPEWIRE_CONFIG_NAME' not in os.environ, 'PIPEWIRE_CONFIG_NAME is not allowed in clients')
limit_total = time.monotonic() + (180 if os.environ.get("BLINDTEXT_MEDIR_CONSUMO") == "1"
                                        else 90 if os.environ.get("BLINDTEXT_HEAPTRACK_LOG") else 30)
child = None
pid_rust = None
pending = bytearray()
total_output = 0
capture = None
captures_verified = set()


def remaining(greatest):
    seconds = min(greatest, limit_total - time.monotonic())
    require(seconds > 0, 'the global time limit of the output ran out')
    return seconds


def reader_command(call_arguments, greatest=2):
    outcome = subprocess.run(call_arguments, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               timeout=remaining(greatest), check=False)
    require(outcome.returncode == 0,
           f'{call_arguments[0]} failed: {outcome.stderr.decode(errors="replace")}')
    require(len(outcome.stdout) <= 4 * 1024 * 1024, 'the answer of a tool is too large')
    return outcome.stdout


def objects(greatest=2):
    outcome = json.loads(reader_command(['pw-dump'], greatest))
    require(isinstance(outcome, list), 'pw-dump gave no list')
    return [accessible_object for accessible_object in outcome if isinstance(accessible_object, dict)]


def properties(accessible_object):
    return accessible_object.get('info', {}).get('props', {})


def integer(input_value):
    try:
        return int(input_value)
    except (ValueError, TypeError):
        return None


configured_values = set()

def validate_profile_path(file_path: str) -> Path:
    user_profile = Path(file_path)
    if (not user_profile.is_absolute() or str(user_profile) != file_path
            or not user_profile.parent.is_dir() or user_profile.parent.resolve() != user_profile.parent):
        raise ValueError('the profile needs a normalized absolute path with a canonical parent')
    for candidate in (user_profile, Path(str(user_profile) + '.gz'), Path(str(user_profile) + '.zst')):
        if candidate.exists() or candidate.is_symlink():
            raise ValueError('the destination of the profile has to be free')
    return user_profile


def configure_consumption(environment):
    measure = environment.get('BLINDTEXT_MEDIR_CONSUMO') == '1'
    if not measure:
        require('BLINDTEXT_ORDEN_CONSUMO' not in environment, 'the order of consumption is only allowed when measuring')
        return False, '10', 20, None
    require(environment.get('BLINDTEXT_PROBAR_DESPIERTA') == '1', 'the consumption needs the awake test')
    require(not environment.get('BLINDTEXT_HEAPTRACK_LOG'), 'the consumption cannot go with heaptrack')
    order = environment.get('BLINDTEXT_ORDEN_CONSUMO', '10')
    require(order in ('10', '01'), 'the order of consumption has to be 10 or 01')
    seconds_text = environment.get('BLINDTEXT_CONSUMO_SEGUNDOS', '20')
    require(seconds_text.isdecimal(), 'the seconds of consumption have to be integers')
    seconds = int(seconds_text)
    require(10 <= seconds <= 60, 'the seconds of consumption are not in 10..60')
    name_prefix = environment.get('BLINDTEXT_CONSUMO_SALIDA')
    require(isinstance(name_prefix, str) and bool(name_prefix), 'the output prefix of the consumption is missing')
    for cycle in (1, 2):
        validate_profile_path(name_prefix + f'-{cycle}.json')
    return True, order, seconds, name_prefix


def expected_active(cycle):
    require(cycle in (1, 2), 'invalid cycle')
    starting = order_consumption[cycle - 1] == '1'
    return active_dynamic.get(cycle, starting) if test_battery else starting


def read_cpu_process(pid):
    start_ns = time.monotonic_ns()
    with Path(f'/proc/{pid}/stat').open('rb') as file_item:
        gross = file_item.read(MAX_STAT_BYTES + 1)
    require(len(gross) <= MAX_STAT_BYTES, 'stat is too large')
    spoken_text = gross.decode('utf-8', errors='strict')
    stat = analyze_stat(spoken_text, pid)
    require(stat.current_status not in ('Z', 'X', 'x'), 'a process died during the measurement')
    end_ns = time.monotonic_ns()
    return dict(stat=stat, bruto=spoken_text, inicio_ns=start_ns, fin_ns=end_ns)


def pid_server_private():
    spoken_text = os.environ.get('BLINDTEXT_PIPEWIRE_PID', '')
    require(spoken_text.isdecimal(), 'the pid of the private server is missing')
    pid = int(spoken_text)
    require(pid > 1 and pid not in (pid_rust, os.getpid()), 'invalid pid of the server')
    with Path(f'/proc/{pid}/status').open('rb') as file_item:
        status = file_item.read(65537)
    require(len(status) <= 65536, 'the status of the server is too large')
    parent_node = re.search(rb'^PPid:\s*(\d+)\s*$', status, re.MULTILINE)
    require(parent_node is not None and int(parent_node.group(1)) == os.getpid(),
           'the server is not a child of the private launcher')
    require(Path(os.readlink(f'/proc/{pid}/exe')).name == 'pipewire',
           'the private pid is not of pipewire')
    return pid


def verify_graph_consumption(cycle):
    listing = objects()
    node, serial = awake_source(listing, cycle)
    require(not node_links(listing, node), 'links came back during the measurement')
    return dict(nodo=node, serial=serial, objetos=listing)


def validate_consumption_request(cycle, active):
    require(measure_consumption and cycle in awake_verified and cycle in detached
           and cycle not in closed_items and cycle not in consumptions_verified,
           'request of consumption out of order or repeated')
    require(active == int(expected_active(cycle)), 'the mode of the consumption is not the expected one')


def measure_cycle_consumption(cycle, active):
    validate_consumption_request(cycle, active)
    graph_before = verify_graph_consumption(cycle)
    server_pid = pid_server_private()
    pids = dict(rust=pid_rust, pipewire=server_pid)
    identities = {object_name: read_cpu_process(pid)['stat'].starttime for object_name, pid in pids.items()}
    clk_tck = os.sysconf('SC_CLK_TCK')
    require(isinstance(clk_tck, int) and clk_tck > 0, 'invalid CLK_TCK')
    require(remaining(180) >= seconds_consumption + 2, 'the global time limit is too short for the interval')
    warmup_start_ns = time.monotonic_ns()
    time.sleep(2)
    warmup_end_ns = time.monotonic_ns()
    before = {object_name: read_cpu_process(pid) for object_name, pid in pids.items()}
    # no pw-tool, child polling or additional reading within the interval.
    time.sleep(seconds_consumption)
    after = {object_name: read_cpu_process(pid) for object_name, pid in pids.items()}
    results = {}
    for object_name in pids:
        prior_state, later = before[object_name], after[object_name]
        require(prior_state['stat'].starttime == identities[object_name], 'the pid changed during the warm-up')
        elapsed_ns = later['fin_ns'] - prior_state['fin_ns']
        require(elapsed_ns >= seconds_consumption * 1_000_000_000, 'the interval of consumption is too short')
        calculation = delta_cpu(prior_state['stat'], later['stat'], elapsed_ns, clk_tck)
        results[object_name] = dict(pid=pids[object_name], elapsed_ns=elapsed_ns, calculo=calculation,
                                 antes={**prior_state, 'stat': prior_state['stat']._asdict()},
                                 despues={**later, 'stat': later['stat']._asdict()})
    require(pid_server_private() == server_pid, 'the pid of the private server changed')
    graph_after = verify_graph_consumption(cycle)
    require(graph_before['serial'] == graph_after['serial'], 'the identity of the node changed during the measurement')
    sum_fields = ('cpu_percent', 'user_seconds', 'system_seconds',
                  'quantization_error_seconds', 'quantization_error_percent')
    summed_total = {data_field: sum(outcome['calculo'][data_field] for outcome in results.values())
            for data_field in sum_fields}
    file_path = validate_profile_path(prefix_consumption + f'-{cycle}.json')
    with file_path.open('x') as file_item:
        json.dump(dict(ciclo=cycle, activa=active, orden=order_consumption, segundos_solicitados=seconds_consumption,
                       clk_tck=clk_tck, warmup_inicio_ns=warmup_start_ns, warmup_fin_ns=warmup_end_ns,
                       procesos=results, suma=summed_total, grafo_antes=graph_before, grafo_despues=graph_after),
                  file_item, ensure_ascii=False)
        file_item.write('\n')
    require(child.poll() is None and child.stdin is not None, 'the child ended before the consumption was released')
    # how long ago the interval began and ended, for the child to look at its own callbacks
    told_ns = time.monotonic_ns()
    ago = [told_ns - before['rust']['fin_ns'], told_ns - after['rust']['inicio_ns']]
    child.stdin.write(f'consumo-finalizado-{cycle} {ago[0]} {ago[1]}\n'.encode('ascii'))
    child.stdin.flush()
    consumptions_verified.add(cycle)
    print(f'consumo medido ciclo {cycle} activa {active} archivo {file_path}', flush=True)


def is_descendant(pid, ancestor):
    if pid <= 1 or ancestor <= 1:
        return False
    current_item = pid
    seen_items = set()
    for _ in range(65):
        if current_item == ancestor:
            return True
        if current_item <= 1 or current_item in seen_items:
            return False
        seen_items.add(current_item)
        try:
            current_status = Path(f'/proc/{current_item}/status').read_text()
        except OSError:
            return False
        match_result = re.search(r'^PPid:\s*(\d+)\s*$', current_status, re.MULTILINE)
        if match_result is None:
            return False
        current_item = int(match_result.group(1))
    return False


def select_ports(listing, cycle, upper_bound=None):
    nodes = [accessible_object for accessible_object in listing
             if accessible_object.get('type', '').startswith('PipeWire:Interface:Node')]
    clients = {accessible_object['id']: properties(accessible_object) for accessible_object in listing
                if accessible_object.get('type', '').startswith('PipeWire:Interface:Client')}
    def node_pid(accessible_object):
        props = properties(accessible_object)
        client = clients.get(integer(props.get('client.id')), {})
        return integer(client.get('pipewire.sec.pid', client.get('application.process.id')))
    source_items = [accessible_object for accessible_object in nodes
               if properties(accessible_object).get('node.name') == 'blindtext'
               and node_pid(accessible_object) == pid_rust]
    sinks = [accessible_object for accessible_object in nodes
                 if properties(accessible_object).get('node.name') == 'blindtext.audio.nulo'
                 and properties(accessible_object).get('media.class') == 'Audio/Sink']
    if len(source_items) != 1 or len(sinks) != 1:
        return None
    props = properties(source_items[0])
    if test_awake:
        awake_source(listing, cycle)
    frequency = frequencies_speech[cycle] if test_speech else 48000
    require(props.get('node.latency') == f'{128 * cycle}/{frequency}', 'another latency was requested')
    require(props.get('media.name') == 'blindtext' and props.get('media.category') == 'Playback'
           and props.get('media.role') == 'Accessibility', 'the identity of the media is another')
    require(props.get('node.autoconnect') is True, 'the intention to connect automatically is missing')
    source_object, output_sink = source_items[0]['id'], sinks[0]['id']
    ports = [accessible_object for accessible_object in listing
               if accessible_object.get('type', '').startswith('PipeWire:Interface:Port')]

    def port(node, direction_value, audio_channel):
        candidates = [accessible_object['id'] for accessible_object in ports
                      if integer(properties(accessible_object).get('node.id')) == node
                      and accessible_object.get('info', {}).get('direction') == direction_value
                      and properties(accessible_object).get('audio.channel') == audio_channel]
        return candidates[0] if len(candidates) == 1 else None

    channels = ('FL', 'FR') if test_stereo else ('MONO',)
    outputs = [port(source_object, 'output', audio_channel) for audio_channel in channels]
    entries = [port(output_sink, 'input', audio_channel) for audio_channel in ('FL', 'FR')]
    capture_node = None
    capture_inputs = []
    if test_stereo:
        candidates = [accessible_object for accessible_object in nodes
                      if properties(accessible_object).get('node.name') == capture['nombre']
                      and node_pid(accessible_object) == capture['proceso'].pid]
        if len(candidates) != 1:
            return None
        capture_node = candidates[0]['id']
        capture_inputs = [port(capture_node, 'input', audio_channel) for audio_channel in ('FL', 'FR')]
    if None in outputs + entries + capture_inputs:
        # each operation shares the link deadline; the call without a deadline serves the fixtures.
        def configure(call_arguments):
            if upper_bound is None:
                return reader_command(call_arguments)
            budget = min(2, upper_bound - time.monotonic())
            require(budget > 0, 'the time limit to configure the ports ran out')
            return reader_command(call_arguments, budget)

        # without a session manager only the nodes identified by this trial are configured.
        if source_object not in configured_values:
            arrangement = 'channels = 2 position = [ FL FR ]' if test_stereo else 'channels = 1 position = [ MONO ]'
            configure(['pw-cli', 'set-param', str(source_object), 'PortConfig',
                     '{ direction = Output mode = dsp format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 ' + arrangement + ' } }'])
            configured_values.add(source_object)
        for node in (output_sink, capture_node):
            if node is not None and node not in configured_values:
                configure(['pw-cli', 'set-param', str(node), 'PortConfig',
                         '{ direction = Input mode = dsp format = { mediaType = audio mediaSubtype = raw format = F32P rate = 48000 channels = 2 position = [ FL FR ] } }'])
                configured_values.add(node)
        return None
    if test_stereo:
        links = list(zip(outputs, entries)) + list(zip(outputs, capture_inputs))
    else:
        links = [(outputs[0], input_entry) for input_entry in entries]
    return source_object, output_sink, links


def boolean_property(input_value):
    if input_value is True or input_value == 'true':
        return True
    if input_value is False or input_value == 'false':
        return False
    return None


def awake_source(listing, cycle, validate_property=True):
    clients = {accessible_object['id']: properties(accessible_object) for accessible_object in listing
                if accessible_object.get('type', '').startswith('PipeWire:Interface:Client')}
    source_items = []
    drivers = []
    for accessible_object in listing:
        if not accessible_object.get('type', '').startswith('PipeWire:Interface:Node'):
            continue
        props = properties(accessible_object)
        if props.get('node.name') == 'Dummy-Driver':
            drivers.append(accessible_object)
        client = clients.get(integer(props.get('client.id')), {})
        pid = integer(client.get('pipewire.sec.pid', client.get('application.process.id')))
        if props.get('node.name') == 'blindtext' and pid == pid_rust:
            source_items.append(accessible_object)
    require(len(source_items) == 1, 'its own single node is missing during the awake test')
    require(len(drivers) == 1, 'the private server has no single Dummy-Driver')
    source_object = source_items[0]
    props = properties(source_object)
    if validate_property:
        require(boolean_property(props.get('node.always-process')) is expected_active(cycle), 'always-process is not that of the cycle')
    require(boolean_property(props.get('node.pause-on-idle')) is True, 'pause-on-idle is not on')
    serial = integer(props.get('object.serial'))
    require(serial is not None and serial > 0, 'its own node has no object.serial')
    previous = serials_awake.setdefault(cycle, serial)
    require(serial == previous, 'its own node was replaced during the test')
    return source_object['id'], serial


def node_links(listing, node):
    owners = {accessible_object['id']: integer(properties(accessible_object).get('node.id')) for accessible_object in listing
                    if accessible_object.get('type', '').startswith('PipeWire:Interface:Port')}
    links = []
    for accessible_object in listing:
        if not accessible_object.get('type', '').startswith('PipeWire:Interface:Link'):
            continue
        info, props = accessible_object.get('info', {}), properties(accessible_object)
        output_result = integer(info.get('output-port-id', props.get('link.output.port')))
        input_entry = integer(info.get('input-port-id', props.get('link.input.port')))
        output_node_item = integer(info.get('output-node-id', props.get('link.output.node')))
        input_node_item = integer(info.get('input-node-id', props.get('link.input.node')))
        if output_node_item is None:
            output_node_item = owners.get(output_result)
        if input_node_item is None:
            input_node_item = owners.get(input_entry)
        require(output_node_item is not None and input_node_item is not None,
               'a link without known ends: that there are no edges cannot be proved')
        if node in (output_node_item, input_node_item):
            require(output_result is not None and input_entry is not None, 'its own link has no ports')
            links.append((output_result, input_entry))
    return links


def save_awake_evidence(listing, cycle, stage, node, serial):
    name_prefix = os.environ.get('BLINDTEXT_EVIDENCIA_DESPIERTA')
    if name_prefix is None:
        file_path = runtime.parent / f'despierta-{cycle}-{stage}.json'
    else:
        require(bool(name_prefix), 'empty prefix of the awake evidence')
        file_path = validate_profile_path(name_prefix + f'-{cycle}-{stage}.json')
    with file_path.open('x') as file_item:
        json.dump(dict(ciclo=cycle, etapa=stage, pid=pid_rust, nodo=node, serial=serial,
                       objetos=listing), file_item, ensure_ascii=False)
        file_item.write('\n')
    print(f'despierta evidencia ciclo {cycle} etapa {stage} archivo {file_path}', flush=True)


def disconnect_links(cycle):
    require(cycle in serials_awake, 'unlinking without a previous identity of its own node')
    upper_bound = time.monotonic() + remaining(10)
    before = True
    last_error = None
    while time.monotonic() < upper_bound:
        require(child.poll() is None, 'the example ended before unlinking')
        listing = objects(min(2, upper_bound - time.monotonic()))
        node, serial = awake_source(listing, cycle)
        links = node_links(listing, node)
        if before:
            require(bool(links), 'its own node already had no links before the request')
            save_awake_evidence(listing, cycle, 'antes', node, serial)
            before = False
        if not links:
            save_awake_evidence(listing, cycle, 'despues', node, serial)
            (runtime / f'salida-desenlazada-{cycle}').touch(exist_ok=False)
            return
        output_result, input_entry = links[0]
        try:
            reader_command(['pw-link', '-d', str(output_result), str(input_entry)],
                    min(2, upper_bound - time.monotonic()))
        except RuntimeError as error:
            last_error = str(error)
        # re-enumerate also after an error: negotiation or destruction may change the IDs.
        time.sleep(min(0.05, max(0, upper_bound - time.monotonic()), remaining(0.05)))
    if last_error is not None:
        print(f'last error when unlinking: {last_error}', file=sys.stderr, flush=True)
    raise RuntimeError('its own node still has links after ten seconds')


def validate_awake_control(cycle, active, panes, increment):
    require(test_awake and cycle in prepared_items and cycle in detached
           and cycle not in closed_items and cycle not in awake_verified,
           'awake check out of order or repeated')
    require(active == int(expected_active(cycle)) and panes == 5, 'awake check with a wrong mode or wrong windows')
    require((active == 1 and increment > 0) or (active == 0 and increment == 0),
           'the awake callbacks are not those of the positive/negative check')
    awake_verified.add(cycle)


def configure_battery(environment, consumption):
    test_operation = environment.get('BLINDTEXT_PROBAR_BATERIA') == '1'
    if test_operation:
        require(environment.get('BLINDTEXT_PROBAR_DESPIERTA') == '1', 'battery needs the awake test')
        require(not consumption, 'battery cannot go with measuring the consumption')
        name_prefix = environment.get('BLINDTEXT_EVIDENCIA_BATERIA')
        if name_prefix is not None:
            require(bool(name_prefix), 'empty prefix of the battery evidence')
            for cycle in (1, 2):
                for step in (1, 2):
                    validate_profile_path(name_prefix + f'-{cycle}-{step}.json')
    return test_operation


def expected_battery_change(cycle, step):
    require(cycle in (1, 2) and step in (1, 2), 'invalid cycle or step of the battery')
    starting = order_consumption[cycle - 1] == '1'
    return not starting if step == 1 else starting


def request_battery_change(cycle, step, active):
    keycode = (cycle, step)
    require(test_battery and cycle in awake_verified and cycle in detached
           and cycle in serials_awake
           and cycle not in closed_items and keycode not in battery_requested,
           'battery request out of order or repeated')
    require(step == 1 or (cycle, 1) in battery_verified, 'step two before the first one was checked')
    require(active == int(expected_battery_change(cycle, step)), 'the battery state is not that of the expected step')
    battery_requested.add(keycode)
    active_dynamic[cycle] = bool(active)
    upper_bound = time.monotonic() + remaining(10)
    while time.monotonic() < upper_bound:
        require(child.poll() is None, 'the example ended during the battery change')
        listing = objects(min(2, upper_bound - time.monotonic()))
        # allow the previous value to stay visible; identity, pause and edges are invariants.
        node, serial = awake_source(listing, cycle, validate_property=False)
        require(not node_links(listing, node), 'links came back during the battery change')
        source_object = next(accessible_object for accessible_object in listing if accessible_object.get('id') == node)
        if boolean_property(properties(source_object).get('node.always-process')) is bool(active):
            name_prefix = os.environ.get('BLINDTEXT_EVIDENCIA_BATERIA')
            file_path = (runtime.parent / f'bateria-{cycle}-{step}.json' if name_prefix is None
                    else validate_profile_path(name_prefix + f'-{cycle}-{step}.json'))
            with file_path.open('x') as file_item:
                json.dump(dict(ciclo=cycle, paso=step, activa=active, pid=pid_rust,
                               nodo=node, serial=serial, objetos=listing), file_item, ensure_ascii=False)
                file_item.write('\n')
            (runtime / f'bateria-propiedad-{cycle}-{step}').touch(exist_ok=False)
            print(f'bateria propiedad comprobada ciclo {cycle} paso {step} activa {active} archivo {file_path}', flush=True)
            return
        time.sleep(min(0.05, max(0, upper_bound - time.monotonic()), remaining(0.05)))
    raise RuntimeError('the battery property did not change in ten seconds')


def validate_battery_control(cycle, step, active, panes, increment):
    keycode = (cycle, step)
    require(test_battery and keycode in battery_requested and keycode not in battery_verified
           and cycle not in closed_items, 'battery check out of order or repeated')
    require(step == 1 or (cycle, 1) in battery_verified, 'check of step two before the first one')
    require(active == int(expected_battery_change(cycle, step)) == int(expected_active(cycle))
           and panes == 5, 'battery check with a wrong mode or wrong windows')
    require((active == 1 and increment > 0) or (active == 0 and increment == 0),
           'the battery callbacks are not those of the requested state')
    battery_verified.add(keycode)


def start_capture(cycle):
    global capture
    require(capture is None, 'the previous capture is still active')
    require(os.access('/usr/bin/pw-cat', os.X_OK), 'the native pw-cat is missing')
    capture_prefix = os.environ.get('BLINDTEXT_CAPTURA_ESTEREO')
    if capture_prefix is not None:
        require(bool(capture_prefix), 'empty prefix of the capture')
        file_path = validate_profile_path(capture_prefix + f'-{cycle}.f32')
        path_record = validate_profile_path(capture_prefix + f'-{cycle}.log')
    else:
        file_path = runtime.parent / f'estereo-captura-{cycle}.f32'
        path_record = runtime.parent / f'estereo-captura-{cycle}.log'
    object_name = f'blindtext.prueba.captura.{cycle}'
    # exclusive stdout prevents pw-cat from truncating an existing file.
    with file_path.open('xb') as capture_stdout:
        registration = path_record.open('xb')
        try:
            procedure = subprocess.Popen(
                ['/usr/bin/pw-cat', '--record', '--raw', '--target', '0', '--rate', '48000',
                 '--channels', '2', '--channel-map', 'FL,FR', '--format', 'f32',
                 '-P', '{ node.name = ' + object_name + ' node.autoconnect = false }', '-'],
                stdin=subprocess.DEVNULL, stdout=capture_stdout, stderr=registration,
                close_fds=True)
        except BaseException:
            show_capture_error(dict(ruta=file_path, registro=registration))
            registration.close()
            raise
    capture = dict(proceso=procedure, ruta=file_path, registro=registration, nombre=object_name,
                   ciclo=cycle, fase_a=False, fase_b=False)


def show_capture_error(current_item):
    print(f'stereo capture: data {current_item["ruta"]}; log {current_item["registro"].name}',
          file=sys.stderr, flush=True)
    try:
        with open(current_item['registro'].name, 'rb') as file_item:
            file_item.seek(0, os.SEEK_END)
            file_item.seek(max(0, file_item.tell() - 4096))
            pending_queue = file_item.read(4096)
    except OSError as error:
        print(f'the log of the capture could not be read: {error}', file=sys.stderr, flush=True)
        return
    if pending_queue:
        print(pending_queue.decode(errors='replace'), file=sys.stderr, flush=True)


def capture_data():
    if not capture['ruta'].exists():
        return b''
    with capture['ruta'].open('rb') as file_item:
        data = file_item.read(MAX_FRAMES * 8 + 1)
    require(len(data) <= MAX_FRAMES * 8, 'the stereo capture is too large')
    return data


def probe_capture():
    if capture is None:
        return
    require(capture['proceso'].poll() is None, 'pw-cat ended before the output closed')
    data = capture_data()
    # a write may split a frame; the final parser requires all the bytes.
    complete_values = len(data) - len(data) % 8
    a, b = analyze_stereo(data[:complete_values], final=False)
    cycle = capture['ciclo']
    if a >= 512 and not capture['fase_a']:
        (runtime / f'estereo-fase-a-{cycle}').touch(exist_ok=False)
        capture['fase_a'] = True
    if b >= 512 and not capture['fase_b']:
        require(capture['fase_a'], 'phase b without a capture of phase a')
        (runtime / f'estereo-fase-b-{cycle}').touch(exist_ok=False)
        capture['fase_b'] = True


def close_capture(validate_value=False):
    global capture
    if capture is None:
        return
    current_item = capture
    try:
        procedure = current_item['proceso']
        interrupted = procedure.poll() is None
        if interrupted:
            procedure.send_signal(signal.SIGINT)
            try:
                procedure.wait(timeout=2)
            except subprocess.TimeoutExpired:
                procedure.kill()
                procedure.wait(timeout=2)
                require(not validate_value, 'pw-cat did not close in time')
        if validate_value:
            require(current_item['fase_a'] and current_item['fase_b'], 'capture without both gates')
            require(interrupted, 'pw-cat ended before the controlled interruption')
            # pw-cat 1.4.2 returns 1 when recording is interrupted: only drain returns 0.
            require(procedure.returncode in (0, 1, -signal.SIGINT),
                   f'pw-cat ended with an unexpected status: {procedure.returncode}')
            print(f'estereo cierre captura ciclo {current_item["ciclo"]} sigint propio estado {procedure.returncode}', flush=True)
            a, b = analyze_stereo(capture_data())
            print(f'estereo transportado ciclo {current_item["ciclo"]} fase_a {a} fase_b {b}', flush=True)
            print(f'estereo captura ciclo {current_item["ciclo"]} datos {current_item["ruta"]} '
                  f'registro {current_item["registro"].name}', flush=True)
            captures_verified.add(current_item['ciclo'])
    except BaseException:
        show_capture_error(current_item)
        raise
    finally:
        if not validate_value:
            show_capture_error(current_item)
        current_item['registro'].close()
        capture = None


def current_links(listing):
    links = {}
    for accessible_object in listing:
        if not accessible_object.get('type', '').startswith('PipeWire:Interface:Link'):
            continue
        info = accessible_object.get('info', {})
        props = properties(accessible_object)
        output_result = integer(info.get('output-port-id', props.get('link.output.port')))
        input_entry = integer(info.get('input-port-id', props.get('link.input.port')))
        if output_result is None or input_entry is None:
            continue
        couple = (output_result, input_entry)
        require(couple not in links, 'repeated links for the same ports')
        links[couple] = info.get('state')
    return links


def associate(cycle):
    upper_bound = time.monotonic() + remaining(10)
    last_item = []
    last_error = None
    configured_values.clear()
    if test_stereo:
        start_capture(cycle)
    while time.monotonic() < upper_bound:
        if child.poll() is not None:
            print(json.dumps(last_item, ensure_ascii=False), file=sys.stderr, flush=True)
            raise RuntimeError('the example ended before linking')
        if test_stereo:
            probe_capture()
        last_item = objects(min(2, upper_bound - time.monotonic()))
        selection = select_ports(last_item, cycle, upper_bound)
        if selection is not None:
            source_object, output_sink, desired = selection
            current_items = current_links(last_item)
            faults = [couple for couple in desired if current_items.get(couple) == 'error']
            require(not faults, f'links that pipewire refused: {faults}')
            if all(current_items.get(couple) in ('paused', 'active') for couple in desired):
                print(f'enlazado ciclo {cycle}: pid {pid_rust}, nodos {source_object}->{output_sink}, '
                      f'puertos actuales {desired}', flush=True)
                (runtime / f'salida-enlazada-{cycle}').touch(exist_ok=False)
                return
            missing_items = [couple for couple in desired if couple not in current_items]
            if missing_items:
                # only one link per snapshot: negotiating may recreate the remaining ports.
                output_result, input_entry = missing_items[0]
                try:
                    reader_command(['pw-link', str(output_result), str(input_entry)],
                            min(2, upper_bound - time.monotonic()))
                except RuntimeError as error:
                    # select nodes again by pid and ports by channel; never reuse IDs.
                    last_error = str(error)
        time.sleep(min(0.05, max(0, upper_bound - time.monotonic()), remaining(0.05)))
    if last_error is not None:
        print(f'last error when linking: {last_error}', file=sys.stderr, flush=True)
    print(json.dumps(last_item, ensure_ascii=False), file=sys.stderr, flush=True)
    raise RuntimeError('the negotiated links are missing after ten seconds')


def text_line(selector):
    global total_output
    line_limit = time.monotonic() + remaining(10)
    while b'\n' not in pending:
        probe_capture()
        require(time.monotonic() < line_limit, 'the example did not publish its marker in time')
        if not selector.select(min(0.02, remaining(10))):
            continue
        block_segment = os.read(child.stdout.fileno(), 4096)
        if not block_segment:
            return None
        total_output += len(block_segment)
        require(total_output <= 65536, 'the output of the example is too large')
        pending.extend(block_segment)
    spoken_text, _, remainder = pending.partition(b'\n')
    pending[:] = remainder
    return spoken_text.decode('utf-8', errors='strict').strip()


try:
    measure_consumption, order_consumption, seconds_consumption, prefix_consumption = configure_consumption(os.environ)
    test_battery = configure_battery(os.environ, measure_consumption)
    child_stdin = subprocess.PIPE if measure_consumption else subprocess.DEVNULL
    heaptrack_path = os.environ.get('BLINDTEXT_HEAPTRACK_LOG')
    if heaptrack_path:
        user_profile = validate_profile_path(heaptrack_path)
        child = subprocess.Popen(['heaptrack', '-o', str(user_profile), sys.argv[1]],
                                stdin=child_stdin, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, close_fds=True)
    else:
        child = subprocess.Popen([sys.argv[1]], stdin=child_stdin, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, close_fds=True)
    os.set_blocking(child.stdout.fileno(), False)
    test_cutoff = os.environ.get('BLINDTEXT_PROBAR_CORTE') == '1'
    test_fade = os.environ.get('BLINDTEXT_PROBAR_FUNDIDO') == '1'
    normal_speech = os.environ.get('BLINDTEXT_PROBAR_VOZ') == '1'
    test_speech_cutoff = os.environ.get('BLINDTEXT_PROBAR_CORTE_VOZ') == '1'
    test_speech = normal_speech or test_speech_cutoff
    test_mix = os.environ.get('BLINDTEXT_PROBAR_MEZCLA') == '1'
    test_stereo = os.environ.get('BLINDTEXT_PROBAR_ESTEREO') == '1'
    test_awake = os.environ.get('BLINDTEXT_PROBAR_DESPIERTA') == '1'
    if test_awake and 'BLINDTEXT_EVIDENCIA_DESPIERTA' in os.environ:
        awake_prefix = os.environ['BLINDTEXT_EVIDENCIA_DESPIERTA']
        require(bool(awake_prefix), 'empty prefix of the awake evidence')
        for evidence_cycle in (1, 2):
            for stage in ('antes', 'despues'):
                validate_profile_path(awake_prefix + f'-{evidence_cycle}-{stage}.json')
    require(not test_stereo or sys.byteorder == 'little', 'the stereo parser needs little-endian f32')
    if test_stereo and 'BLINDTEXT_CAPTURA_ESTEREO' in os.environ:
        capture_prefix = os.environ['BLINDTEXT_CAPTURA_ESTEREO']
        require(bool(capture_prefix), 'empty prefix of the capture')
        for capture_cycle in (1, 2):
            for suffix in ('.f32', '.log'):
                validate_profile_path(capture_prefix + f'-{capture_cycle}' + suffix)
    require(sum((test_cutoff, test_fade, normal_speech, test_speech_cutoff, test_mix, test_stereo, test_awake)) <= 1, 'choose only one output test')
    checked_mixes = set()
    awake_verified = set()
    battery_requested = set()
    battery_verified = set()
    active_dynamic = {}
    consumptions_verified = set()
    detached = set()
    serials_awake = {}
    checked_stereos = set()
    checked_speech_cutoffs = set()
    frequencies_speech = {}
    checked_voices = set()
    checked_fades = set()
    checked_cutoffs = set()
    prepared_items = set()
    closed_items = set()
    checked_fallbacks = set()
    complete_item = False
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        while True:
            spoken_text = text_line(selector)
            if spoken_text is None:
                break
            print(spoken_text, flush=True)
            battery_change = re.fullmatch(r'bateria cambio solicitado ciclo ([12]) paso ([12]) activa ([01])', spoken_text)
            battery_control = re.fullmatch(r'bateria nativa comprobada ciclo ([12]) paso ([12]) activa ([01]) ventanas (\d+) incremento (\d+)', spoken_text)
            if battery_change:
                request_battery_change(*map(int, battery_change.groups()))
            if battery_control:
                validate_battery_control(*map(int, battery_control.groups()))
            consumption_ready = re.fullmatch(r'consumo listo ciclo ([12]) activa ([01])', spoken_text)
            if consumption_ready:
                measure_cycle_consumption(*map(int, consumption_ready.groups()))
            remove_links = re.fullmatch(r'despierta quitar enlaces ciclo ([12])', spoken_text)
            awake_control = re.fullmatch(r'despierta nativa comprobada ciclo ([12]) activa ([01]) ventanas (\d+) incremento (\d+)', spoken_text)
            if remove_links:
                cycle = int(remove_links.group(1))
                require(test_awake and cycle in prepared_items and cycle not in closed_items
                       and cycle not in detached, 'request of unlinking out of order or repeated')
                disconnect_links(cycle)
                detached.add(cycle)
            if awake_control:
                validate_awake_control(*map(int, awake_control.groups()))
            prepared_item = re.fullmatch(r'salida preparada pid (\d+) ciclo ([12])', spoken_text)
            closed_item = re.fullmatch(r'salida cerrada ciclo ([12]) callbacks (\d+) procesadas (\d+) muestras (\d+)', spoken_text)
            measurement = re.fullmatch(r'reservas ciclo ([12]) rust (\d+) callbacks_completos 2', spoken_text)
            cutoff = re.fullmatch(r'corte nativo comprobado ciclo ([12]) descartadas 175 nuevas 192', spoken_text)
            fade = re.fullmatch(r'fundido nativo comprobado ciclo ([12]) salida 96 entrada 96 nuevas 192', spoken_text)
            speech_frequency = re.fullmatch(r'voz frecuencia (\d+) ciclo ([12])', spoken_text)
            voice = re.fullmatch(r'voz nativa comprobada ciclo ([12]) frecuencia (\d+) sintetizadas (\d+) aceptadas (\d+) copiadas (\d+) no_cero (\d+)', spoken_text)
            speech_cutoff = re.fullmatch(r'corte voz comprobado ciclo ([12]) pcm_pendiente (\d+) audio_descartado (\d+) antiguas_copiadas (\d+) antiguas_aceptadas (\d+)', spoken_text)
            if speech_cutoff:
                cycle, pending_items, dropped_items, copied_items, accepted_items = map(int, speech_cutoff.groups())
                require(test_speech_cutoff and cycle in prepared_items and cycle not in closed_items
                       and cycle not in checked_speech_cutoffs and pending_items > 0 and dropped_items > 0
                       and copied_items + dropped_items == accepted_items,
                       'cut of the voice without discarding, or that keeps old data')
                checked_speech_cutoffs.add(cycle)
            stereo = re.fullmatch(r'estereo nativo comprobado ciclo ([12]) fase_a (\d+) fase_b (\d+) voz_consumida (\d+) sonidos_consumidos (\d+)', spoken_text)
            if stereo:
                cycle, a, b, consumed_speech, consumed_sounds = map(int, stereo.groups())
                require(test_stereo and cycle in prepared_items and cycle not in closed_items
                       and cycle not in checked_stereos and a >= 512 and b >= 512
                       and consumed_speech == consumed_sounds == a + b,
                       'stereo without phases or without its own consumption')
                checked_stereos.add(cycle)
            mix = re.fullmatch(r'mezcla nativa comprobada ciclo ([12]) mezcladas (\d+) post_mute (\d+) voz_consumida (\d+) sonidos_consumidos (\d+)', spoken_text)
            if mix:
                cycle, mixed, later_items, consumed_speech, consumed_sound = map(int, mix.groups())
                require(test_mix and cycle in prepared_items and cycle not in closed_items
                       and cycle not in checked_mixes and mixed >= 512
                       and later_items > 0 and consumed_speech == consumed_sound == later_items,
                       'mix without its own consumption or without later output')
                checked_mixes.add(cycle)
            if speech_frequency:
                frequency, cycle = map(int, speech_frequency.groups())
                require(test_speech and 0 < frequency <= 2147483647
                       and cycle == len(prepared_items) + 1 and cycle not in frequencies_speech,
                       'the rate of the voice is invalid or repeated')
                frequencies_speech[cycle] = frequency
            if voice:
                cycle, frequency, synthesized, accepted_items, copied_items, no_zero = map(int, voice.groups())
                require(test_speech and cycle in prepared_items and cycle not in checked_voices
                       and frequency == frequencies_speech.get(cycle)
                       and synthesized == accepted_items == copied_items > 0 and 0 < no_zero <= copied_items,
                       'the voice was not wholly delivered or has another rate')
                require(not test_speech_cutoff or cycle in checked_speech_cutoffs, 'the test of the cut of the voice is missing')
                checked_voices.add(cycle)
            if fade:
                cycle = int(fade.group(1))
                require(test_fade and cycle in prepared_items and cycle not in checked_fades,
                       'fade out of order or without its test mode')
                checked_fades.add(cycle)
            if cutoff:
                cycle = int(cutoff.group(1))
                require(test_cutoff and cycle in prepared_items and cycle not in checked_cutoffs,
                       'cut out of order or without its test mode')
                checked_cutoffs.add(cycle)
            if measurement:
                cycle, reservations = map(int, measurement.groups())
                require(cycle in prepared_items and cycle not in closed_items and cycle not in checked_fallbacks, 'measurement out of order')
                require((cycle == 1 and reservations > 0) or (cycle == 2 and reservations == 0), 'wrong check of the allocations')
                checked_fallbacks.add(cycle)
            if prepared_item:
                pid, cycle = map(int, prepared_item.groups())
                if pid_rust is None:
                    pid_rust = pid
                require(pid == pid_rust and cycle not in prepared_items, 'invalid marker of the stream')
                require((heaptrack_path and is_descendant(pid_rust, child.pid))
                       or (not heaptrack_path and pid_rust == child.pid),
                       'the pid of rust is not of the private launcher')
                require(cycle == len(prepared_items) + 1, 'cycles out of order')
                if cycle == 2:
                    require(1 in closed_items, 'a second stream before the first one closed')
                require(not test_speech or cycle in frequencies_speech, 'the rate of the voice is missing')
                prepared_items.add(cycle)
                associate(cycle)
            elif closed_item:
                cycle, callbacks, processed_items, samples = map(int, closed_item.groups())
                require(cycle in prepared_items and cycle not in closed_items, 'close without a stream or repeated')
                require(callbacks >= 4 and processed_items > 0 and samples > 0, 'there were no real audio callbacks')
                require(not test_cutoff or cycle in checked_cutoffs, 'the native test of the cut is missing')
                require(not test_fade or cycle in checked_fades, 'the native test of the fade is missing')
                require(not test_speech or cycle in checked_voices, 'the native test of the voice is missing')
                require(not test_mix or cycle in checked_mixes, 'the native test of the mix is missing')
                require(not test_awake or cycle in awake_verified, 'the native awake test is missing')
                require(not measure_consumption or cycle in consumptions_verified, 'the measurement of the consumption of the cycle is missing')
                require(not test_battery or {(cycle, 1), (cycle, 2)} <= battery_verified,
                       'both battery steps are missing before the close')
                if test_stereo:
                    require(cycle in checked_stereos, 'the native stereo test is missing')
                    close_capture(validate_value=True)
                closed_items.add(cycle)
            elif spoken_text == 'salida nula comprobada ciclos 2; reservas rust medidas, sin latencia ni malloc c':
                require(closed_items == checked_fallbacks == {1, 2}, 'summary before the cycles and the allocations were checked')
                complete_item = True
    require(child.wait(timeout=remaining(2)) == 0, 'the example ended with an error')
    require(complete_item and prepared_items == closed_items == {1, 2}, 'the test is not complete')
    require(not test_stereo or captures_verified == {1, 2}, 'the carried stereo captures are missing')
    require(not test_awake or awake_verified == detached == {1, 2},
           'the positive/negative checks of the awake output are missing')
    require(not measure_consumption or consumptions_verified == {1, 2}, 'the intervals of consumption are missing')
    require(not test_battery or battery_verified == battery_requested == {(1, 1), (1, 2), (2, 1), (2, 2)},
           'the battery changes of both cycles are missing')
    if heaptrack_path:
        # an absent, empty, ambiguous or linked profile does not certify the capture.
        candidates = [Path(heaptrack_path + suffix) for suffix in ('', '.gz', '.zst')]
        profiles = [p for p in candidates if p.is_file() and not p.is_symlink()
                    and p.stat().st_size > 0]
        require(len(profiles) == 1, 'heaptrack did not leave one regular profile that is not empty')
    Path(sys.argv[2]).write_text('dos ciclos comprobados\n')
finally:
    try:
        close_capture()
    finally:
        if child is not None:
            if child.stdin is not None:
                try:
                    child.stdin.close()
                except BrokenPipeError:
                    pass
            # audio-null.sh cleans the private group; this wrapper ends the Popen launcher.
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=2)
            if child.stdout is not None:
                # keep pending diagnostic even if the link failed before it was read.
                remainder = bytes(pending)
                try:
                    block_segment = os.read(child.stdout.fileno(), max(1, 65536 - len(remainder)))
                except BlockingIOError:
                    block_segment = b''
                if block_segment:
                    remainder += block_segment
                if remainder:
                    print(remainder.decode(errors='replace'), file=sys.stderr, flush=True)
                child.stdout.close()
PY
# the variables reach only this child and its descendants.
(
  PATH="$name_prefix/bin:$PATH"
  LD_LIBRARY_PATH="$name_prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  SPA_PLUGIN_DIR="$name_prefix/lib/spa-0.2"
  PIPEWIRE_MODULE_DIR="$name_prefix/lib/pipewire-0.3"
  PIPEWIRE_CONFIG_DIR="$name_prefix/share/pipewire"
  export PATH LD_LIBRARY_PATH SPA_PLUGIN_DIR PIPEWIRE_MODULE_DIR PIPEWIRE_CONFIG_DIR
  unset PIPEWIRE_CONFIG_NAME PIPEWIRE_RUNTIME_DIR PIPEWIRE_REMOTE
  for reader_command in pw-link pw-dump python3; do
    command -v "$reader_command" >/dev/null 2>&1 || {
      printf 'error: %s is missing\n' "$reader_command" >&2
      exit 2
    }
  done
  exec "$root/scripts/audio-null.sh" -- python3 "$temporary/verificar.py" "$1" "$temporary/aceptado"
)
[ -f "$temporary/aceptado" ] || { printf 'error: the driver did not confirm both cycles\n' >&2; exit 1; }
