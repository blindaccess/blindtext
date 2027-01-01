import contextlib
import os
import shutil
import signal
import socket
import subprocess
import tempfile
import time
from pathlib import Path
from types import FrameType
from typing import Never

import uno
from com.sun.star.connection import NoConnectException


def connect(pipe: str) -> object:
    context = uno.getComponentContext()
    resolver = context.ServiceManager.createInstanceWithContext(
        "com.sun.star.bridge.UnoUrlResolver", context
    )
    deadline = time.monotonic() + 30
    while True:
        try:
            return resolver.resolve(f"uno:{pipe};urp;StarOffice.ComponentContext")
        except NoConnectException:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.2)


def stop(_signal: int, _frame: FrameType | None) -> Never:
    raise SystemExit(0)


def prepare_profile(profile: str) -> None:
    user = Path(profile) / "user"
    user.mkdir()
    (user / "registrymodifications.xcu").write_text(
        '<oor:items xmlns:oor="http://openoffice.org/2001/registry">'
        '<item oor:path="/org.openoffice.Setup/Product">'
        '<prop oor:name="WhatsNew" oor:op="fuse"><value>false</value></prop>'
        '</item><item oor:path="/org.openoffice.Office.Common/Misc">'
        '<prop oor:name="ShowTipOfTheDay" oor:op="fuse"><value>false</value></prop>'
        "</item></oor:items>",
        encoding="utf-8",
    )


def main() -> None:
    signal.signal(signal.SIGTERM, stop)
    profile = tempfile.mkdtemp(prefix="blindtext-writer-", dir=os.environ["XDG_RUNTIME_DIR"])
    prepare_profile(profile)
    with socket.socket() as port:
        port.bind(("127.0.0.1", 0))
        pipe = f"socket,host=127.0.0.1,port={port.getsockname()[1]}"
    environment = os.environ.copy()
    environment["SAL_USE_VCLPLUGIN"] = "gtk3"
    environment["SAL_FORCE_ACCESSIBILITY"] = "1"
    process = subprocess.Popen(
        [
            "/usr/bin/soffice",
            "--writer",
            "--norestore",
            "--nodefault",
            "--nologo",
            f"-env:UserInstallation={uno.systemPathToFileUrl(profile)}",
            f"--accept={pipe};urp;StarOffice.ServiceManager",
        ],
        env=environment,
    )
    document = None
    desktop = None
    try:
        context = connect(pipe)
        desktop = context.ServiceManager.createInstanceWithContext(
            "com.sun.star.frame.Desktop", context
        )
        document = desktop.loadComponentFromURL("private:factory/swriter", "_blank", 0, ())
        text = document.Text
        text.String = "abc"
        cursor = text.createTextCursor()
        cursor.gotoStart(False)
        controller = document.CurrentController
        controller.select(cursor)
        controller.Frame.ComponentWindow.setFocus()
        with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
            steps.write(f"{time.monotonic_ns()} texto-ventana\n")
        while True:
            time.sleep(1)
    finally:
        if document is not None:
            try:
                cursor = document.Text.createTextCursor()
                cursor.gotoStart(False)
                cursor.goRight(1, False)
                cursor.goRight(1, True)
                print(
                    f"text={document.Text.String!r} second-weight={cursor.CharWeight}", flush=True
                )
                document.dispose()
            except Exception as error:  # noqa: BLE001 # any failure is told, and the rest goes on
                print(f"could not inspect the document: {error}", flush=True)
        if desktop is not None:
            # Writer may have ended by itself
            with contextlib.suppress(Exception):
                desktop.terminate()
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
