"""Open the GTK4 list of the milestone 1 scenario inside the text harness."""

import os
from pathlib import Path
import sys
import time

with Path(os.environ["PASO_ARCHIVO"]).open("a", encoding="utf-8") as steps:
    print(f"{time.monotonic_ns()} texto-ventana", file=steps)
os.environ.update(ESCENARIO="lista", SIN_TEXTO="1")
application = Path(os.environ["BLINDTEXT_SCRIPTS"]) / "test-application-gtk.py"
os.execv(sys.executable, [sys.executable, str(application), "4", "14400"])
