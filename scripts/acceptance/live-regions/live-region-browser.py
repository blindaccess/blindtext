import argparse
import os
import subprocess
import time
from collections.abc import Iterator
from contextlib import contextmanager
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
from urllib.parse import quote


# Opens the browser with a throwaway profile and the bus probe.
def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("page", type=Path)
    args = parser.parse_args()
    profile = Path(os.environ["XDG_RUNTIME_DIR"]) / "live-regions-firefox"
    profile.mkdir()
    (profile / "user.js").write_text(
        'user_pref("app.update.auto", false);\n'
        'user_pref("network.captive-portal-service.enabled", false);\n'
        'user_pref("network.connectivity-service.enabled", false);\n'
        'user_pref("datareporting.policy.dataSubmissionEnabled", false);\n'
        'user_pref("accessibility.force_disabled", 0);\n'
        'user_pref("browser.startup.homepage_override.mstone", "ignore");\n',
        encoding="utf-8",
    )
    with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
        print(f"{time.monotonic_ns()} texto-ventana", file=steps)
    if probe := os.environ.get("LIVE_REGION_PROBE"):
        start_probe(probe)
    command = browser_command(profile)
    if os.environ.get("LIVE_REGION_HTTP") == "1":
        with serve_fixture(args.page) as address:
            return subprocess.run([*command, address], check=False).returncode
    os.execvp(command[0], [*command, args.page.as_uri()])  # noqa: S606 # this program becomes the other one


# Keep browser preferences identical across fixture transports.
def browser_command(profile: Path) -> list[str]:
    if os.environ["LIVE_BROWSER"] == "chromium":
        return [
            "chromium",
            "--force-renderer-accessibility=complete",
            "--kiosk",
            "--ozone-platform=wayland",
            "--disable-gpu",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--user-data-dir=" + str(profile),
        ]
    os.environ["MOZ_ENABLE_WAYLAND"] = "1"
    return ["firefox-esr", "--no-remote", "--profile", str(profile), "--kiosk"]


# Serve the fixture and its sibling pages on an ephemeral loopback port.
@contextmanager
def serve_fixture(page: Path) -> Iterator[str]:
    page = page.resolve(strict=True)
    handler = partial(SimpleHTTPRequestHandler, directory=page.parent)
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        runner = Thread(target=server.serve_forever, daemon=True)
        runner.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/{quote(page.name)}"
        finally:
            server.shutdown()
            runner.join()


# Captures the accessibility signals if the rehearsal asks for a probe.
def start_probe(probe: str) -> None:
    subprocess.Popen(["/usr/bin/python3", probe])
    address = subprocess.check_output(
        [
            "gdbus",
            "call",
            "--session",
            "--dest",
            "org.a11y.Bus",
            "--object-path",
            "/org/a11y/bus",
            "--method",
            "org.a11y.Bus.GetAddress",
        ],
        encoding="utf-8",
    ).split("'")[1]
    raw = Path(os.environ["PASO_ARCHIVO"]).with_suffix(".raw-events")
    with raw.open("w", encoding="utf-8") as output:
        subprocess.Popen(
            [
                "dbus-monitor",
                "--address",
                address,
                "type='signal',interface='org.a11y.atspi.Event.Object',member='TextChanged'",
                "type='signal',interface='org.a11y.atspi.Event.Object',member='ChildrenChanged'",
                "type='signal',interface='org.a11y.atspi.Event.Object',member='Announcement'",
            ],
            stdout=output,
        )


if __name__ == "__main__":
    raise SystemExit(main())
