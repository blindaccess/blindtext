"""Time the f01 scenarios in the live session of a physical machine.

Usage (root): series.py USER SINK FOLDER SCENARIO=COUNT...
FOLDER holds the fixtures of 2026-12-13/latency-scenarios and receives one CSV for each scenario.
Each value goes from the key to the first voice sample on the sink monitor, before the device delay.
"""

import array
import atexit
import fcntl
import os
from pathlib import Path
import pwd
import signal
import struct
import subprocess
import sys
import threading
import time

RATE, FRAMES, LOUD = 48000, 256, 0.002
QUIET, ANSWER, IDLE = 0.25, 4.0, 10.0
CTRL, ENTER, ALT, SPACE, ESCAPE, TAB, INSERT = 29, 28, 56, 57, 1, 15, 110
UP, DOWN, END, R, F10, ONE, HOME = 103, 108, 107, 19, 68, 2, 102
LETTERS = (30, 48, 18, 32, 23, 24, 50, 19)
LIST_STEPS = 39
TARGETS = (("list", "list.py", "Transit"), ("echo", "list.py", "Transit"), ("cut", "list.py", "Transit"),
           ("terminal", "desktop-application.py", "Transit"), ("window", "desktop-application.py", "Transit"),
           ("table", "desktop-application.py", "Transit"), ("idle", "desktop-application.py", "Transit"),
           ("firefox", "navigation-application.py", "Menu trial"),
           ("chromium", "navigation-application.py", "Long route"),
           ("editor", "navigation-application.py", "route.txt"))
SCENARIOS = {name: (program, title) for name, program, title in TARGETS}


class Keyboard:
    """A virtual keyboard that the session treats as a physical one."""

    def __init__(self):
        self.device = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        fcntl.ioctl(self.device, 0x40045564, 1)
        for key in range(1, 128):
            fcntl.ioctl(self.device, 0x40045565, key)
        os.write(self.device, struct.pack("80sHHHHi", b"blindtext-check", 3, 1, 1, 1, 0) + bytes(1024))
        fcntl.ioctl(self.device, 0x5501)

    def emit(self, code, value):
        for kind, number, state in ((1, code, value), (0, 0, 0)):
            os.write(self.device, struct.pack("llHHi", 0, 0, kind, number, state))

    # Press a chord and return the time of its last key.
    def tap(self, *codes):
        for code in codes:
            at = time.monotonic()
            self.emit(code, 1)
            time.sleep(0.02)
        for code in reversed(codes):
            self.emit(code, 0)
        return at


class Monitor:
    """Follow the voice on the monitor of the sink."""

    def __init__(self, sink):
        command = ["pw-cat", "--record", "--raw", "--target", sink, "-P", "stream.capture.sink=true",
                   "--latency", str(FRAMES), "--format", "f32", "--rate", str(RATE), "--channels", "2", "-"]
        self.source = subprocess.Popen(command, stdout=subprocess.PIPE, bufsize=0)
        atexit.register(self.source.kill)
        self.spans, self.lock = [], threading.Lock()
        threading.Thread(target=self.listen, daemon=True).start()

    # Keep the first and last loud sample of each block.
    def listen(self):
        while raw := self.source.stdout.read(FRAMES * 8):
            now, frames = time.monotonic(), len(raw) // 8
            loud = [i // 2 for i, value in enumerate(array.array("f", raw[: frames * 8])) if abs(value) > LOUD]
            if loud:
                with self.lock:
                    self.spans.append((now - (frames - loud[0]) / RATE, now - (frames - loud[-1]) / RATE))

    def clear(self):
        with self.lock:
            self.spans.clear()

    # Wait until nothing has sounded for a while.
    def wait_quiet(self, span=QUIET, limit=20.0):
        begin = time.monotonic()
        while time.monotonic() - begin < span + limit:
            with self.lock:
                last = self.spans[-1][1] if self.spans else begin
            if time.monotonic() - max(last, begin) >= span:
                return
            time.sleep(0.005)

    # Return the first sound after a moment.
    def first_after(self, at):
        while time.monotonic() - at < ANSWER:
            with self.lock:
                found = next((begin for begin, _ in self.spans if begin > at), None)
            if found:
                return found
            time.sleep(0.002)
        return None

    # Return the last sound once the voice has stopped.
    def end_after(self, at):
        time.sleep(0.4)
        with self.lock:
            return max((end for _, end in self.spans if end > at), default=None)


# Leave root and enter the session of the user.
def enter_session(name):
    user = pwd.getpwnam(name)
    os.initgroups(name, user.pw_gid)
    os.setgid(user.pw_gid)
    os.setuid(user.pw_uid)
    runtime = f"/run/user/{user.pw_uid}"
    os.environ.update(XDG_RUNTIME_DIR=runtime, DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/bus",
                      HOME=user.pw_dir, WAYLAND_DISPLAY="wayland-0", LANG="es_AR.UTF-8")


# Names of the active windows, asked in a separate process.
def active_windows():
    program = ('import gi; gi.require_version("Atspi","2.0")\nfrom gi.repository import Atspi\n'
               'desktop=Atspi.get_desktop(0)\nfor i in range(desktop.get_child_count()):\n'
               ' app=desktop.get_child_at_index(i)\n for j in range(app.get_child_count() if app else 0):\n'
               '  window=app.get_child_at_index(j)\n'
               '  if window and window.get_state_set().contains(Atspi.StateType.ACTIVE): print(window.get_name())')
    return subprocess.run([sys.executable, "-I", "-c", program], capture_output=True, text=True).stdout


# Open the application of a scenario and wait for its window.
def open_application(folder, scenario, keyboard):
    program, title = SCENARIOS[scenario]
    work = folder / f"run-{scenario}"
    work.mkdir()
    environment = dict(os.environ, PASO_ARCHIVO=str(work / "steps"), XDG_CONFIG_HOME=str(work),
                       BASELINE_DESKTOP=scenario, BASELINE_NAVIGATION=scenario, SERIES_SCENARIO=scenario,
                       LIVE_REGION_BROWSER=str(folder / "live-region-browser.py"), TMPDIR=str(work))
    subprocess.run(["rm", "-rf", f"{os.environ['XDG_RUNTIME_DIR']}/navigation",
                    f"{os.environ['XDG_RUNTIME_DIR']}/live-regions-firefox"], check=True)
    with (work / "application.log").open("w") as log:
        application = subprocess.Popen([sys.executable, str(folder / program)], env=environment, stdout=log,
                                       stderr=log, start_new_session=True)
    atexit.register(stop, application)
    for attempt in range(40):
        time.sleep(1)
        active = active_windows()
        if title in active:
            return application
        # Escape leaves the overview that GNOME shows after the login.
        if active.strip() == "Main stage":
            keyboard.tap(ESCAPE)
        elif attempt % 10 == 9 and "Firefox" not in active:
            keyboard.tap(ALT, TAB)
    raise SystemExit(f"{scenario}: the window never got the focus: {active!r}")


def stop(application):
    try:
        os.killpg(application.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass


# Put the reading position where the key will be repeated.
def prepare(scenario, keyboard):
    time.sleep({"chromium": 15, "editor": 25, "firefox": 8}.get(scenario, 3))
    chords = {"firefox": [(F10,), (DOWN,)], "chromium": [(INSERT, SPACE)], "terminal": [(INSERT, R)],
              "editor": [(ESCAPE,), (CTRL, ONE), (CTRL, HOME)]}
    for chord in chords.get(scenario, []):
        keyboard.tap(*chord)
        time.sleep(1.5)


# Choose the key of each step.
def key_of(scenario, index):
    if scenario == "list":
        return (UP if index // LIST_STEPS % 2 else DOWN,)
    if scenario == "echo":
        return (LETTERS[index % len(LETTERS)],)
    return {"terminal": (INSERT, END), "window": (ENTER,), "table": (ENTER,), "idle": (TAB,),
            "cut": (CTRL,)}.get(scenario, (DOWN,))


# Time one answer, or for a cut the end of the voice.
def step(scenario, index, keyboard, monitor):
    if scenario == "cut":
        keyboard.tap(INSERT, TAB)
        time.sleep(0.9)
    monitor.clear()
    at = keyboard.tap(*key_of(scenario, index))
    found = monitor.end_after(at) if scenario == "cut" else monitor.first_after(at)
    time.sleep(0.12)
    if scenario != "cut":
        keyboard.tap(CTRL)
    monitor.wait_quiet(IDLE if scenario == "idle" else QUIET)
    return at, found


def percentiles(name, values, missed):
    values.sort()
    chosen = [values[min(len(values) - 1, int(part * len(values)))] for part in (0.5, 0.95, 0.99)]
    print(f"{name}: n={len(values)} missed={missed} p50={chosen[0]:.1f} p95={chosen[1]:.1f} "
          f"p99={chosen[2]:.1f} max={values[-1]:.1f} ms", flush=True)


# Repeat one scenario and keep every sample.
def run(folder, scenario, count, keyboard, monitor):
    application = open_application(folder, scenario, keyboard)
    prepare(scenario, keyboard)
    monitor.wait_quiet()
    two_steps, values, missed, silent = scenario in ("window", "table"), [], 0, 0
    with (folder / f"{scenario}.csv").open("w", buffering=1) as table:
        print("sample,kind,latency_ms", file=table)
        for index in range(count * (2 if two_steps else 1)):
            at, found = step(scenario, index, keyboard, monitor)
            kind = "back" if two_steps and index % 2 else "answer"
            latency = (found - at) * 1000 if found else None
            print(f"{index},{kind},{'' if latency is None else round(latency, 3)}", file=table)
            if kind == "answer" and latency is None:
                missed += 1
            elif kind == "answer":
                values.append(latency)
            # Another key can close the menu: open it again after three silent answers.
            silent = 0 if found else silent + 1
            if silent and silent % 3 == 0:
                print(f"{scenario}: opened again after sample {index}", flush=True)
                keyboard.tap(ESCAPE)
                prepare(scenario, keyboard)
                monitor.wait_quiet()
            if silent >= 9:
                break
    stop(application)
    percentiles(scenario, values or [0.0], missed)
    time.sleep(2)


def main():
    user, sink, folder, *scenarios = sys.argv[1:]
    keyboard = Keyboard()
    enter_session(user)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(4))
    monitor = Monitor(sink)
    time.sleep(2)
    for scenario in scenarios:
        name, _, count = scenario.partition("=")
        run(Path(folder), name, int(count), keyboard, monitor)


if __name__ == "__main__":
    main()
