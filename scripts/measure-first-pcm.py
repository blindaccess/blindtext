#!/usr/bin/python3
"""Links its only stream in the private graph and keeps two complete series."""

from __future__ import annotations

import contextlib
import dataclasses
import json
import os
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from first_pcm import analyze_preparation, read_from


@dataclass(frozen=True)
class Disambiguation:
    source_object: int
    output_sink: int
    output_result: int | None
    entries: tuple[int, ...]
    links: tuple[tuple[int, int, str], ...]


def reader_command(args: list[str]) -> bytes:
    r = subprocess.run(args, capture_output=True, timeout=3, check=False)
    if r.returncode or len(r.stdout) > 4 * 1024 * 1024:
        raise RuntimeError("failed tool " + args[0] + ": " + r.stderr.decode(errors="replace"))
    return r.stdout


def props(o: dict[str, Any]) -> dict[str, Any]:
    return o.get("info", {}).get("props", {})


def number(v: object) -> int | None:
    if isinstance(v, bool):
        return None
    try:
        n = int(v)
        return n if 0 <= n <= 2**32 - 1 else None
    except (TypeError, ValueError):
        return None


def select_item(pid: int) -> Disambiguation | None:
    listing = json.loads(reader_command(["pw-dump"]))
    if not isinstance(listing, list) or not all(isinstance(o, dict) for o in listing):
        raise RuntimeError("unreadable graph")
    clients = {
        o["id"]: number(props(o).get("pipewire.sec.pid", props(o).get("application.process.id")))
        for o in listing
        if o.get("type") == "PipeWire:Interface:Client"
    }
    nodes = [o for o in listing if o.get("type") == "PipeWire:Interface:Node"]
    source_items = [o["id"] for o in nodes if clients.get(number(props(o).get("client.id"))) == pid]
    sinks = [
        o["id"]
        for o in nodes
        if props(o).get("node.name") == "blindtext.audio.nulo"
        and props(o).get("media.class") == "Audio/Sink"
    ]
    if len(source_items) > 1 or len(sinks) > 1:
        raise RuntimeError("ambiguous nodes")
    if not source_items or not sinks:
        return None
    ports = [o for o in listing if o.get("type") == "PipeWire:Interface:Port"]
    outputs = [
        o["id"]
        for o in ports
        if number(props(o).get("node.id")) == source_items[0]
        and o.get("info", {}).get("direction") == "output"
        and props(o).get("audio.channel") == "MONO"
    ]
    entries = {
        o["id"]: props(o)["audio.channel"]
        for o in ports
        if number(props(o).get("node.id")) == sinks[0]
        and o.get("info", {}).get("direction") == "input"
        and props(o).get("audio.channel") in ("FL", "FR")
    }
    links = tuple(
        (
            number(o["info"].get("output-port-id")),
            number(o["info"].get("input-port-id")),
            o["info"].get("state"),
        )
        for o in listing
        if o.get("type") == "PipeWire:Interface:Link" and "info" in o
    )
    if len(outputs) > 1 or len(set(entries.values())) != len(entries):
        raise RuntimeError("ambiguous ports")
    return Disambiguation(
        source_items[0], sinks[0], outputs[0] if outputs else None, tuple(entries), links
    )


def configure(selection: Disambiguation, configured_values: set[Any]) -> None:
    for node, direction_value, channels, lacks in [
        (
            selection.source_object,
            "Output",
            "channels = 1 position = [ MONO ]",
            selection.output_result is None,
        ),
        (
            selection.output_sink,
            "Input",
            "channels = 2 position = [ FL FR ]",
            len(selection.entries) != 2,
        ),
    ]:
        # Reconfiguring a ready sink may remove its monitor ports.
        if not lacks or node in configured_values:
            continue
        reader_command(
            [
                "pw-cli",
                "set-param",
                str(node),
                "PortConfig",
                "{ direction = "
                + direction_value
                + (
                    " mode = dsp format = { mediaType = audio mediaSubtype = raw format = "
                    "F32P rate = 48000 "
                )
                + channels
                + " } }",
            ]
        )
        configured_values.add(node)


def associate(child: subprocess.Popen[bytes]) -> Disambiguation:
    upper_bound = time.monotonic() + 10
    configured_values = set()
    while time.monotonic() < upper_bound:
        if child.poll() is not None:
            raise RuntimeError("the probe ended before linking")
        s = select_item(child.pid)
        if s is not None:
            if s.output_result is None or len(s.entries) != 2:
                configure(s, configured_values)
            else:
                states = {(a, b): e for a, b, e in s.links}
                desired = [(s.output_result, b) for b in s.entries]
                if any(states.get(couple) == "error" for couple in desired):
                    raise RuntimeError("link refused")
                if all(states.get(couple) == "active" for couple in desired):
                    return s
                missing_items = [couple for couple in desired if couple not in states]
                if missing_items:
                    reader_command(["pw-link", *(str(x) for x in missing_items[0])])
        time.sleep(0.02)
    raise RuntimeError("the link was not active in ten seconds")


# Wait for the probe as long as it goes on leaving orders. It watches each phrase by itself, and the
# time of the whole series depends on how long the phrase is.
def wait_for_series(child: subprocess.Popen[bytes], csv: Path, patience: float = 400) -> int:
    size, limit = -1, 0.0
    while True:
        # the last order may come between the last look and the end
        with contextlib.suppress(subprocess.TimeoutExpired):
            return child.wait(timeout=min(1, patience / 4))
        now, written = time.monotonic(), csv.stat().st_size
        if written != size:
            size, limit = written, now + patience
        elif now >= limit:
            raise RuntimeError(f"the probe did not move on in {patience:g} segundos")


def sequence_set(binary: Path, destination: Path, item_index: int) -> int:
    csv = destination / f"serie-{item_index}.csv"
    with (
        csv.open("xb") as output_result,
        (destination / f"serie-{item_index}.log").open("xb") as faults,
    ):
        child = subprocess.Popen(
            [str(binary)], stdin=subprocess.PIPE, stdout=output_result, stderr=faults
        )
        try:
            selection = associate(child)
            child.stdin.write(b"enlazado\n")
            child.stdin.flush()
            child.stdin.close()
            if wait_for_series(child, csv) != 0:
                raise RuntimeError("the probe failed; throw away the partial CSV")
            duration_ns = analyze_preparation(
                (destination / f"serie-{item_index}.log").read_text(encoding="utf-8")
            )
            # a series counts once its orders are there, and not because the probe ended well
            records = read_from(csv)
            (destination / f"preparacion-{item_index}.json").write_text(
                json.dumps(
                    {
                        "duracion_ns": duration_ns,
                        "ambito": "PreparacionEspeak::nueva()",
                    },
                    ensure_ascii=False,
                    indent=2,
                )
                + "\n",
                encoding="utf-8",
            )
            (destination / f"grafo-{item_index}.json").write_text(
                json.dumps(dataclasses.asdict(selection), indent=2) + "\n"
            )
            return records[0].frequency_hz
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


def main() -> None:
    runtime = Path(os.environ["XDG_RUNTIME_DIR"]).resolve()
    if runtime.name != "runtime" or not runtime.parent.name.startswith("blindtext-sesion-audio."):
        raise RuntimeError("it needs the private audio-null.sh")
    binary = Path(sys.argv[1]).resolve(strict=True)
    destination = Path(sys.argv[2])
    destination.mkdir()
    frequencies = {sequence_set(binary, destination, item_index) for item_index in (1, 2)}
    if len(frequencies) != 1:
        raise RuntimeError("both series have different rates")
    print("two complete series of the first PCM, with active links and each stream closed")


if __name__ == "__main__":
    main()
