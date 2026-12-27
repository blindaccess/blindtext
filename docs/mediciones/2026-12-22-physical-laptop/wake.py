"""Compare playback start on a suspended and an awake sink, with the reader stopped."""
import array, atexit, fcntl, os, re, signal, statistics, struct, subprocess, sys, threading, time
CARD = os.open("/dev/snd/hwC0D0", os.O_RDWR)
os.initgroups("user", 1000); os.setgid(1000); os.setuid(1000)
os.environ.update(XDG_RUNTIME_DIR="/run/user/1000", DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/1000/bus", HOME="/home/user")
SOURCE = "alsa_input.pci-0000_00_1b.0.analog-stereo"; SINK = "alsa_output.pci-0000_00_1b.0.analog-stereo"
STATUS = "/proc/asound/card0/pcm0p/sub0/status"
def verb(node, command, value):
    data = bytearray(struct.pack("II", node << 24 | command << 8 | value, 0)); fcntl.ioctl(CARD, 0xC0084811, data)
    return struct.unpack("II", data)[1]
def run(*args): return subprocess.run(args, capture_output=True, text=True)
original = verb(0x15, 0xF01, 0); children = []
def restore():
    for child in children: child.kill()
    verb(0x15, 0x701, original); run("systemctl", "--user", "start", "blindtext.service")
    print("entrada", verb(0x15, 0xF01, 0), "lector", run("systemctl", "--user", "is-active", "blindtext.service").stdout.strip(), flush=True)
atexit.register(restore); signal.signal(signal.SIGTERM, lambda *_: sys.exit(4))
print("power_save", open("/sys/module/snd_hda_intel/parameters/power_save").read().strip())
run("systemctl", "--user", "stop", "blindtext.service")
sink_id = next(l.split()[1].rstrip(",") for l in run("pw-cli", "ls", SINK).stdout.splitlines() if l.strip().startswith("id"))
base = ["pw-cat","--raw","--latency","256","--format","f32","--rate","48000","--channels","2"]
heard = {"at": None, "armed": 0}
def listen(record):
    while True:
        raw = record.stdout.read(48 * 8)
        if len(raw) < 384: return
        now = time.monotonic()
        if heard["armed"] and heard["at"] is None and max(map(abs, array.array("f", raw)[1::2])) > 0.2: heard["at"] = now
def capture():
    record = subprocess.Popen(base+["--record","--target",SOURCE,"-"], stdout=subprocess.PIPE); children.append(record)
    threading.Thread(target=listen, args=(record,), daemon=True).start()
    time.sleep(1); verb(0x15, 0x701, 3); verb(0x0F, 0x705, 0); time.sleep(0.5)
    return record
def closed(): return "closed" in open(STATUS).read()
def suspend():
    for _ in range(3):
        run("pw-cli", "send-command", sink_id, "Suspend", "{}")
        for _ in range(20):
            if closed(): return True
            time.sleep(0.05)
    for _ in range(80):
        if closed(): return True
        time.sleep(0.1)
    return False
square = array.array("f", [v for i in range(9600) for v in [0.05 if (i // 24) % 2 else -0.05] * 2]).tobytes()
def play(listening):
    heard.update(at=None, armed=1); start = time.monotonic()
    player = subprocess.Popen(base+["--playback","-"], stdin=subprocess.PIPE); children.append(player)
    player.stdin.write(square); player.stdin.close(); trigger = None
    while time.monotonic() - start < 1.5 and (trigger is None or (listening and heard["at"] is None)):
        if trigger is None:
            match = re.search(r"trigger_time: ([\d.]+)", open(STATUS).read())
            if match and "RUNNING" in open(STATUS).read(): trigger = float(match.group(1))
        time.sleep(0.001)
    player.wait(); heard["armed"] = 0
    return trigger - start if trigger else None, heard["at"] - start if heard["at"] else None
result = {"dormida": [], "despierta": []}; triggers = []
record = capture()
for mode in ("dormida", "despierta", "despierta", "dormida"):
    keeper = None
    if mode == "despierta":
        keeper = subprocess.Popen(base+["--playback","-"], stdin=open("/dev/zero","rb")); children.append(keeper); time.sleep(0.8)
    for _ in range(12):
        if mode == "dormida" and not suspend(): print("no se suspendio"); continue
        time.sleep(0.15); trigger, sound = play(True)
        if sound: result[mode].append(sound * 1000)
        if mode == "dormida" and trigger: triggers.append(trigger * 1000)
    if keeper: keeper.kill()
record.kill(); time.sleep(0.5)
cold = []
for _ in range(6):
    run("pw-cli", "send-command", sink_id, "Suspend", "{}"); suspend(); time.sleep(3)
    trigger, _ = play(False)
    if trigger: cold.append(trigger * 1000)
def show(name, v): v.sort(); print(name, "n", len(v), *( ["min %.1f p50 %.1f p95 %.1f max %.1f ms" % (v[0], statistics.median(v), v[min(len(v)-1, int(.95*len(v)))], v[-1])] if v else []), flush=True)
for name, values in result.items(): show(name + " hasta la senal", values)
show("dormida hasta arrancar el dispositivo", triggers); show("sin captura, hasta arrancar el dispositivo", cold)
