"""Measure DAC to ADC delay through the codec's internal mixer; store only delays."""
import array, atexit, fcntl, os, re, signal, statistics, struct, subprocess, sys, threading, time
CARD = os.open("/dev/snd/hwC0D0", os.O_RDWR)
os.initgroups("user", 1000); os.setgid(1000); os.setuid(1000)
os.environ.update(XDG_RUNTIME_DIR="/run/user/1000", DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/1000/bus", HOME="/home/user")
SINK = "alsa_output.pci-0000_00_1b.0.analog-stereo"; SOURCE = "alsa_input.pci-0000_00_1b.0.analog-stereo"
def verb(node, command, value):
    data = bytearray(struct.pack("II", node << 24 | command << 8 | value, 0))
    fcntl.ioctl(CARD, 0xC0084811, data)
    return struct.unpack("II", data)[1]
original = verb(0x15, 0xF01, 0)
print("entrada original", original, "mezclador", verb(0x0B, 0xF01, 0))
children = []
def restore():
    for child in children: child.kill()
    verb(0x15, 0x701, original); print("entrada restaurada", verb(0x15, 0xF01, 0), flush=True)
atexit.register(restore)
signal.signal(signal.SIGTERM, lambda *_: sys.exit(4))
def idle():
    out = subprocess.run(["gdbus","call","--session","--dest","org.gnome.Mutter.IdleMonitor","--object-path","/org/gnome/Mutter/IdleMonitor/Core","--method","org.gnome.Mutter.IdleMonitor.GetIdletime"],capture_output=True,text=True).stdout
    return int(re.search(r"uint64 (\d+)", out).group(1))
def link(a, b):
    for _ in range(30):
        if subprocess.run(["pw-link", a, b], capture_output=True).returncode == 0: return
        time.sleep(0.1)
    raise SystemExit(f"sin enlace {a} {b}")
silence = array.array("f", [0.0]) * (2 * 14400)
pulse = array.array("f", silence)
for i in range(24): pulse[2*i] = pulse[2*i+1] = 0.06 if i < 12 else -0.06
def peak_start(channel, floor):
    top = max(map(abs, channel))
    if top < floor: return None
    return next(i for i, v in enumerate(channel) if abs(v) > top / 2)
def delay(kind):
    match = re.search(r"delay\s*:\s*(-?\d+)", open(f"/proc/asound/card0/pcm0{kind}/sub0/status").read())
    return int(match.group(1)) if match else None
def poll(stop, seen):
    while not stop.is_set():
        for kind in "pc":
            value = delay(kind)
            if value is not None: seen[kind].append(value)
        time.sleep(0.0007)
for frames, choice in ((128, 7), (64, 3), (128, 3), (256, 3)):
    base = ["pw-cat","--raw","--latency",str(frames),"--format","f32","--rate","48000","--channels","2"]
    record = subprocess.Popen(base+["--record","--target","0","-P",'{ node.name=blindtext-loop }',"-"], stdout=subprocess.PIPE); children.append(record)
    link(SINK+":monitor_FL", "blindtext-loop:input_FL"); link(SOURCE+":capture_FL", "blindtext-loop:input_FR")
    time.sleep(0.5); verb(0x15, 0x701, choice); verb(0x0F, 0x705, 0)
    play = subprocess.Popen(base+["--playback","-"], stdin=subprocess.PIPE); children.append(play)
    def feed(player=play):
        try:
            for _ in range(42): player.stdin.write(pulse.tobytes()); player.stdin.flush()
            player.stdin.close()
        except BrokenPipeError: pass
    threading.Thread(target=feed, daemon=True).start()
    stop, seen = threading.Event(), {"p": [], "c": []}
    threading.Thread(target=poll, args=(stop, seen), daemon=True).start()
    raw = record.stdout.read(48000 * 8 * 13); stop.set()
    selector = verb(0x15, 0xF01, 0)
    record.kill(); play.kill()
    data = array.array("f", raw); out, back = data[0::2], data[1::2]
    delays, i, levels = [], 24000, []
    while i < len(out) - 9600:
        if abs(out[i]) > 0.004:
            window = back[i:i+4800]; start = peak_start(window, 0.05); levels.append(max(map(abs, window)))
            if start is not None: delays.append(start)
            i += 9600
        else: i += 1
    noise = max(map(abs, back[-9600:-4800])) if False else 0
    q = lambda v, f: sorted(v)[min(len(v)-1, int(f*len(v)))]
    print("  salida p2/p50/p98", *(q(seen["p"], f) for f in (.02,.5,.98)), "entrada p2/p50/p98", *(q(seen["c"], f) for f in (.02,.5,.98)))
    print(f"cuanto={frames} selector={selector} pulsos={len(levels)} medidos={len(delays)} nivel={statistics.median(levels) if levels else 0:.4f} ruido={noise:.5f}", "cuadros min/p50/max", (min(delays), statistics.median(delays), max(delays)) if delays else None, flush=True)
    if idle() < 3000: raise SystemExit("cortado: hay uso")
