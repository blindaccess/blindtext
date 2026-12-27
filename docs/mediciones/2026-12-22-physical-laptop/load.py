"""Hold each quantum with a silent stream and count new graph errors on the physical sink."""
import re, subprocess, sys, time
SECONDS = 14
def idle():
    out = subprocess.run(["gdbus","call","--session","--dest","org.gnome.Mutter.IdleMonitor","--object-path",
        "/org/gnome/Mutter/IdleMonitor/Core","--method","org.gnome.Mutter.IdleMonitor.GetIdletime"],capture_output=True,text=True).stdout
    return int(re.search(r"uint64 (\d+)", out).group(1))
def rows(text):
    found = {}
    for line in text.splitlines():
        parts = line.split()
        if len(parts) > 8 and parts[0] == "R":
            name = parts[-1]
            if name.startswith("alsa_output") or name == "blindtext":
                found.setdefault(name, []).append((int(parts[2]), int(parts[8]), parts[4], parts[5]))
    return found
def delays():
    text = open("/proc/asound/card0/pcm0p/sub0/status").read()
    match = re.search(r"delay\s*:\s*(-?\d+)", text)
    return int(match.group(1)) if match else None
load = [subprocess.Popen(["sh","-c","while :; do :; done"]) for _ in range(2)]
import atexit, threading, os
atexit.register(lambda: [p.kill() for p in load])
def guard():
    while True:
        time.sleep(0.5)
        if idle() < 3000:
            print("cortado: hay uso", flush=True); [p.kill() for p in load]; os._exit(3)
threading.Thread(target=guard, daemon=True).start()
for frames in (64, 128, 256):
    silent = subprocess.Popen(["pw-cat","--playback","--raw","--latency",str(frames),"--format","f32","--rate","48000","--channels","2","-"],
                              stdin=open("/dev/zero","rb"),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    time.sleep(1.5)
    top = subprocess.Popen(["pw-top","-b","-n",str(SECONDS)],stdout=subprocess.PIPE,text=True)
    sample = []
    end = time.monotonic() + SECONDS - 2
    while time.monotonic() < end:
        value = delays()
        if value is not None: sample.append(value)
        time.sleep(0.011)
    text, _ = top.communicate(timeout=30)
    silent.terminate()
    sample.sort()
    pick = lambda q: sample[min(len(sample)-1, int(q*len(sample)))]
    print(f"pedido={frames} inactivo_ms={idle()} delay_cuadros n={len(sample)} p50={pick(.5)} p95={pick(.95)} max={sample[-1]}")
    for name, values in rows(text).items():
        values = values[1:]
        print("  ", name, "cuantos", sorted({v[0] for v in values}), "errores", values[0][1], "->", values[-1][1], "ultimo", values[-1][2:], flush=True)
