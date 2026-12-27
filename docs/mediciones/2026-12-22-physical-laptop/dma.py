"""Compare timer wake latency with and without a zero CPU latency request, in ABBA order."""
import ctypes, os, struct, time
os.sched_setscheduler(0, os.SCHED_FIFO, os.sched_param(20))
PERIOD = 5_333_333
libc = ctypes.CDLL(None, use_errno=True)
class Spec(ctypes.Structure): _fields_ = [("s", ctypes.c_long), ("n", ctypes.c_long)]
def series(count=1400):
    late = []
    target = time.monotonic_ns() + PERIOD
    for _ in range(count):
        spec = Spec(target // 10**9, target % 10**9)
        libc.clock_nanosleep(1, 1, ctypes.byref(spec), None)
        late.append((time.monotonic_ns() - target) / 1000)
        target += PERIOD
    return late
def usage():
    return [int(open(f"/sys/devices/system/cpu/cpu{c}/cpuidle/state2/time").read()) for c in (0, 1)]
data = {"normal": [], "sin_reposo": []}
for mode in ("normal", "sin_reposo", "sin_reposo", "normal"):
    handle = None
    if mode == "sin_reposo":
        handle = os.open("/dev/cpu_dma_latency", os.O_WRONLY); os.write(handle, struct.pack("i", 0))
    before, start = usage(), time.monotonic()
    data[mode] += series()
    span = (time.monotonic() - start) * 2e6
    print(mode, "C2 %.0f%%" % (100 * sum(b - a for a, b in zip(before, usage())) / span))
    if handle is not None: os.close(handle)
for mode, late in data.items():
    late.sort()
    print(mode, "n", len(late), *(f"p{q}={late[min(len(late)-1,int(q*len(late)/100))]:.1f}us" for q in (50, 95, 99)), f"max={late[-1]:.1f}us")
