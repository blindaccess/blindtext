import os
import runpy
import subprocess
import time
from pathlib import Path


# Reuses the DevTools channel and the AT-SPI registry of the window bench.
def run_browser() -> None:
    tools = runpy.run_path(os.environ["WINDOW_DEVTOOLS"])
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    profile = runtime / "minimized-browser"
    profile.mkdir()
    bus = tools["suscribir"]()
    channel = tools["CanalDevTools"](profile)
    browser = subprocess.Popen(
        [
            "bash",
            "-c",
            'input=$1; output=$2; shift 2; exec chromium "$@" 3<"$input" 4>"$output"',
            "chromium",
            str(channel.comandos),
            str(channel.respuestas),
            "--ozone-platform=wayland",
            "--force-renderer-accessibility=complete",
            "--disable-gpu",
            "--disable-background-networking",
            "--no-first-run",
            "--no-default-browser-check",
            "--remote-debugging-pipe",
            "--user-data-dir=" + str(profile / "profile"),
            (
                "data:text/html,<title>Prueba de minimizar</title><button autofocus>Resultado "
                "visible</button>"
            ),
        ]
    )
    try:
        with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
            print(f"{time.monotonic_ns()} texto-ventana", file=steps)
        tools["esperar_eventos"](6500)
        page = next(
            item
            for item in channel.pedir("Target.getTargets")["targetInfos"]
            if item["type"] == "page"
        )
        window = channel.pedir("Browser.getWindowForTarget", {"targetId": page["targetId"]})[
            "windowId"
        ]
        for state in ("minimized", "normal"):
            request = runtime / ("request-" + state)
            for attempt in range(120):
                if request.exists():
                    break
                tools["esperar_eventos"](100)
            else:
                raise TimeoutError(state)
            channel.pedir(
                "Browser.setWindowBounds",
                {
                    "windowId": window,
                    "bounds": {"windowState": state},
                },
            )
            tools["esperar_eventos"](350)
            response = channel.pedir("Browser.getWindowBounds", {"windowId": window})
            if response["bounds"]["windowState"] != state:
                raise SystemExit(f"the window is not {state}: {response}")
            print(f"window {state}", flush=True)
        tools["esperar_eventos"](5000)
    finally:
        channel.cerrar()
        browser.terminate()
        browser.wait(3)
        bus.close_sync(None)


run_browser()
