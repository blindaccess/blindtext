#!/usr/bin/env python3
"""Ejecutor y validador de la sonda síncrona eSpeak NG."""
import argparse
import csv
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import time

VALUES = (10, 20, 60, 120)
ORDERS = ((10,20,20,10), (20,60,60,20), (60,120,120,60), (120,10,10,120))
SAFE_ENV = ("PATH", "LD_LIBRARY_PATH", "LANG", "LC_ALL", "LC_CTYPE", "ESPEAK_DATA_PATH")
HEADER = "phase,index,status,wall_start_ns,wall_end_ns,wall_ns,cpu_start_ns,cpu_end_ns,cpu_ns,callback_count,positive_count,zero_count,first_block_samples,first_positive_callback,first_signal_callback,first_positive_delta_ns,first_signal_delta_ns,total_samples,global_signal_sample,has_signal,clock_error".split(",")
META_NAMES = ("initialize_status", "output_status", "voice_status", "rate_status",
              "pitch_status", "volume_status", "frequency", "voice_name",
              "voice_identifier", "version", "guard_signal", "terminate_status")

def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()

def parse_args():
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", help="ruta absoluta al ejecutable C ya compilado")
    parser.add_argument("--dest", help="directorio absoluto nuevo para resultados")
    parser.add_argument("--self-check", action="store_true", help="valida fixtures positivos y negativos")
    return parser.parse_args()

def make_config(exe_arg, dest_arg):
    exe = pathlib.Path(exe_arg).resolve(strict=True)
    dest = pathlib.Path(dest_arg)
    if not dest.is_absolute() or dest.exists():
        raise ValueError("dest debe ser absoluta e inexistente")
    dest.mkdir(parents=True)
    env = {key: os.environ[key] for key in SAFE_ENV if key in os.environ}
    env.pop("LD_PRELOAD", None)
    (dest / "environment.json").write_text(json.dumps(env, indent=2, sort_keys=True) + "\n")
    metadata = {"created_unix_ns": time.time_ns(), "runner_python": sys.version,
                "executable": str(exe), "executable_sha256": sha(exe),
                "abi_target": "eSpeak NG 1.52.0",
                "contrato_paquete": "Debian 1.52.0+dfsg-5; min_buffer_length=49", "timeout_seconds_per_case": 35,
                "environment_allowlist": env, "ld_preload_set": False,
                "order": [list(order) for order in ORDERS], "expected_cases": 16,
                "expected_rows_per_process": 26, "values_ms": list(VALUES)}
    return exe, dest, env, metadata

def run_case(exe, dest, env, posicion):
    run, rep, pos, ms = posicion
    case = f"case_{run:02d}_r{rep}_p{pos}_{ms}ms"
    stdout = dest / f"{case}.stdout"
    stderr = dest / f"{case}.stderr"
    inicio_ns = time.monotonic_ns()
    with stdout.open("xb") as salida, stderr.open("xb") as errores:
        proc = subprocess.Popen([str(exe), str(ms)], stdout=salida,
                                stderr=errores, env=env, close_fds=True)
        try:
            result = proc.wait(timeout=35)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=3)
            result = "timeout"
    fin_ns = time.monotonic_ns()
    rows, meta, occurrences = read_process(stdout)
    record = {"case":case, "request_ms":ms, "repetition":rep, "position":pos,
              "returncode":result, "row_count":len(rows), **meta,
              "pid":proc.pid, "inicio_monotonic_ns":inicio_ns, "fin_monotonic_ns":fin_ns,
              "meta_occurrences":occurrences, "stdout":stdout.name, "stderr":stderr.name,
              "stdout_sha256":sha(stdout), "stderr_sha256":sha(stderr)}
    (dest / f"{case}.json").write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    for row in rows:
        row.update(case=case, request_ms=ms, repetition=rep, position=pos)
    return record, rows

def read_process(stdout_path):
    rows, meta, counts = [], {}, {}
    for line in stdout_path.read_text(errors="replace").splitlines():
        fields = line.split(",")
        if fields[0] == "META" and len(fields) >= 3:
            meta[fields[1]] = ",".join(fields[2:])
            counts[fields[1]] = counts.get(fields[1], 0) + 1
        elif fields[0] == "ROW" and len(fields) == len(HEADER) + 1:
            rows.append(dict(zip(HEADER, fields[1:])))
    for name in META_NAMES:
        meta.setdefault(name, "")
        counts.setdefault(name, 0)
    return rows, meta, counts

def expected_phases():
    return [("guard", 0), ("initial", 0)] + [("warm", i) for i in range(1, 5)] + [
        ("measure", i) for i in range(5, 25)]

def validate_case(case, rows):
    errors = []
    if case.get("returncode") != 0: errors.append("process status is not zero")
    if len(rows) != 26: errors.append(f"row count {len(rows)} != 26")
    if len(rows) != 26: return errors
    actual = [(r["phase"], int(r["index"])) for r in rows]
    if actual != expected_phases(): errors.append("phase/index sequence differs")
    if case.get("meta_occurrences", {}).get("initialize_status") != 1: errors.append("initialize count != 1")
    if case.get("meta_occurrences", {}).get("terminate_status") != 1: errors.append("terminate count != 1")
    for name in ("initialize_status", "output_status", "voice_status", "rate_status",
                 "pitch_status", "volume_status", "terminate_status"):
        if case.get(name) != "0": errors.append(f"{name} is not zero")
    if case.get("guard_signal") != "1": errors.append("guard did not produce signal")
    if not case.get("voice_name") or not case.get("voice_identifier"): errors.append("voice identity missing")
    if "1.52.0" not in case.get("version", ""): errors.append("runtime version is not 1.52.0")
    if not case.get("frequency") or int(case["frequency"]) <= 0: errors.append("frequency invalid")
    try:
        request_ms = int(case.get("request_ms", 0))
    except (TypeError, ValueError):
        request_ms = 0
        errors.append("request window is invalid")
    expected_chunk = {10: 1081, 20: 1081, 60: 1324, 120: 2647}[request_ms]
    for row in rows:
        errors.extend(validate_row(row, expected_chunk))
    return errors

def validate_row(row, expected_chunk):
    errors = []
    values = {}
    keys = ("status", "clock_error", "wall_start_ns", "wall_end_ns", "wall_ns",
            "cpu_start_ns", "cpu_end_ns", "cpu_ns", "callback_count",
            "positive_count", "zero_count", "first_block_samples",
            "first_positive_callback", "first_signal_callback",
            "first_positive_delta_ns", "first_signal_delta_ns", "total_samples",
            "global_signal_sample", "has_signal")
    for key in keys:
        try:
            values[key] = int(row[key])
        except (KeyError, TypeError, ValueError):
            errors.append(f"row {row.get('phase')}/{row.get('index')}: invalid {key}")
            values[key] = 0
    num = values.__getitem__
    if num("status") != 0: errors.append(f"row {row['phase']}/{row['index']}: synth status")
    if num("clock_error") != 0: errors.append(f"row {row['phase']}/{row['index']}: clock error")
    ws, we, wall = num("wall_start_ns"), num("wall_end_ns"), num("wall_ns")
    cs, ce, cpu = num("cpu_start_ns"), num("cpu_end_ns"), num("cpu_ns")
    if not (ws <= we and we - ws == wall and cs <= ce and ce - cs == cpu):
        errors.append(f"row {row['phase']}/{row['index']}: invalid clock interval")
    cb, pos, zero = num("callback_count"), num("positive_count"), num("zero_count")
    if cb != pos + zero: errors.append(f"row {row['phase']}/{row['index']}: callback counts disagree")
    first_pos, first_signal_cb = num("first_positive_callback"), num("first_signal_callback")
    if pos <= 0 or first_pos < 1 or first_pos > cb:
        errors.append(f"row {row['phase']}/{row['index']}: no positive callback")
    if first_signal_cb < first_pos or first_signal_cb > cb:
        errors.append(f"row {row['phase']}/{row['index']}: invalid first signal callback")
    first_delta, signal_delta = num("first_positive_delta_ns"), num("first_signal_delta_ns")
    if first_delta < 0 or signal_delta < 0 or first_delta > wall or signal_delta > wall or signal_delta < first_delta:
        errors.append(f"row {row['phase']}/{row['index']}: callback delta exceeds wall interval")
    if num("first_signal_callback") < 1 or num("has_signal") != 1:
        errors.append(f"row {row['phase']}/{row['index']}: no signal callback")
    samples, signal = num("total_samples"), num("global_signal_sample")
    if samples <= 0 or signal < 0 or signal >= samples:
        errors.append(f"row {row['phase']}/{row['index']}: invalid signal sample index")
    if row["phase"] != "guard" and num("first_block_samples") != expected_chunk:
        errors.append(f"row {row['phase']}/{row['index']}: first chunk != {expected_chunk}")
    return errors

def validate_all(cases, rows):
    errors = []
    if len(cases) != 16: errors.append(f"case count {len(cases)} != 16")
    if len(rows) != 416: errors.append(f"row count {len(rows)} != 416")
    for ms in VALUES:
        subset = [case for case in cases if case["request_ms"] == ms]
        if len(subset) != 4: errors.append(f"{ms}ms case count != 4")
        statuses = {case["returncode"] for case in subset}
        if statuses != {0}: errors.append(f"{ms}ms process statuses are not stable zero")
    by_case = {case["case"]: [] for case in cases}
    for row in rows:
        if row["case"] in by_case: by_case[row["case"]].append(row)
    for case in cases:
        errors.extend(f"{case['case']}: {msg}" for msg in validate_case(case, by_case[case["case"]]))
    return errors

def save_csv(path, fields, rows):
    with path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)

def save_results(dest, cases, rows, metadata, errors):
    save_csv(dest / "samples.csv", ["case", "request_ms", "repetition", "position"] + HEADER, rows)
    fields = list(cases[0]) if cases else ["case"]
    save_csv(dest / "cases.csv", fields, cases)
    metadata.update(case_count=len(cases), row_count=len(rows),
                    validation="PASS" if not errors else "FAIL",
                    validation_errors=errors, output_directory=str(dest.resolve()))
    (dest / "metadata.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")

def validate_fixtures():
    case = {key:"0" for key in META_NAMES}
    case.update(case="fixture", request_ms=60, returncode=0, row_count=26,
                voice_name="voz", voice_identifier="id", version="1.52.0",
                frequency="22050", guard_signal="1",
                meta_occurrences={"initialize_status":1, "terminate_status":1})
    rows = []
    for phase, index in expected_phases():
        row = dict.fromkeys(HEADER, "0")
        row.update(phase=phase, index=str(index), status="0", wall_start_ns="100",
                   wall_end_ns="200", wall_ns="100", cpu_start_ns="10", cpu_end_ns="30",
                   cpu_ns="20", callback_count="1", positive_count="1", zero_count="0",
                   first_block_samples="1324", first_positive_callback="1",
                   first_signal_callback="1", first_positive_delta_ns="10",
                   first_signal_delta_ns="11", total_samples="2000",
                   global_signal_sample="20", has_signal="1", clock_error="0")
        rows.append(row)
    case10 = dict(case, request_ms=10)
    rows10 = [dict(row, first_block_samples="1081") for row in rows]
    failures = []
    if validate_case(case10, rows10): failures.append("Debian 49ms fixture rejected")
    if validate_case(case, rows): failures.append("positive fixture rejected")
    case120 = dict(case, request_ms=120)
    rows120 = [dict(row, first_block_samples="2647") for row in rows]
    if validate_case(case120, rows120): failures.append("120ms positive fixture rejected")
    mutations = (
        ("missing row", lambda r: r.pop(), "row count"),
        ("bad order", lambda r: r[2].update(index="9"), "phase/index"),
        ("clock error", lambda r: r[2].update(clock_error="1"), "clock error"),
        ("callback loss", lambda r: r[2].update(callback_count="2"), "counts disagree"),
        ("chunk mismatch", lambda r: r[2].update(first_block_samples="60"), "first chunk"),
        ("signal index", lambda r: r[2].update(global_signal_sample="2000"), "index"),
        ("nonzero status", lambda r: r[2].update(status="3"), "synth status"),
        ("bad number", lambda r: r[2].update(wall_ns="bad"), "invalid wall_ns"),
    )
    for label, change, expected in mutations:
        bad = [dict(row) for row in rows]
        change(bad)
        found = " ".join(validate_case(case, bad))
        if expected not in found: failures.append(f"negative fixture {label} not caught")
    return failures

def main():
    args = parse_args()
    failures = validate_fixtures()
    if failures: raise SystemExit("; ".join(failures))
    if args.self_check:
        print("validator fixtures: PASS")
        return 0
    if sys.version_info < (3, 11): raise SystemExit("se requiere Python 3.11 o posterior")
    if not args.exe or not args.dest: raise SystemExit("--exe y --dest son obligatorios")
    exe, dest, env, metadata = make_config(args.exe, args.dest)
    cases, rows, run = [], [], 0
    for rep, order in enumerate(ORDERS, 1):
        for pos, ms in enumerate(order, 1):
            run += 1
            case, new_rows = run_case(exe, dest, env, (run, rep, pos, ms))
            cases.append(case)
            rows.extend(new_rows)
    errors = validate_all(cases, rows)
    save_results(dest, cases, rows, metadata, errors)
    print(json.dumps({"output_directory":str(dest.resolve()), "cases":len(cases),
                      "rows":len(rows), "validation":"PASS" if not errors else "FAIL",
                      "errors":errors}, indent=2))
    return 0 if not errors else 1

if __name__ == "__main__":
    raise SystemExit(main())
