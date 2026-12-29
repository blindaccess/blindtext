#!/usr/bin/env bash
# Time two readers in turns, key to first sound: compare-readers.sh CHECKOUT OUTPUT OLD NEW [ROUNDS] [ROWS] [LETTERS]
set -euo pipefail
code=$(cd "$1" && pwd); mkdir "$2"; output=$(cd "$2" && pwd)
declare -A reader=([old]=$3 [new]=$4)
rounds=${5:-3}; rows=${6:-120}; letters=${7:-240}
measure="$code/docs/mediciones/2026-12-23-thousand-samples/measure-scenario.sh"

# Move down a list with one reader, up to three times if its session does not start.
time_list() {
    for attempt in 1 2 3; do
        local folder="$output/$1-list-$2"
        rm -rf "$folder"; mkdir "$folder"
        bash "$measure" "$code" "$folder" "${reader[$1]}" list "$rows" && return
        echo "$1 list $2 failed in attempt $attempt" >&2
    done
    return 1
}

# Type letters at twelve per second with one reader.
time_echo() {
    for attempt in 1 2 3; do
        "$code/scripts/measure-external-focus.sh" --sujeto blindtext --escenario eco --eventos "$letters" \
            --binario "${reader[$1]}" --salida "$output/$1-echo-$2" >"$output/$1-echo-$2.log" 2>&1 && return
        echo "$1 echo $2 failed in attempt $attempt" >&2
    done
    return 1
}

# Move the focus in an application without a desktop, where only the reader and the audio take time.
time_focus() {
    "$code/scripts/synthetic-benchmark.sh" --salida "$output/$1-focus-$2.interno" --binario "${reader[$1]}" \
        --eventos 60 --semilla "$2" >"$output/$1-focus-$2.log" 2>&1
}

# The order changes in each round, so a slow moment of the machine does not fall on one reader.
for round in $(seq 1 "$rounds"); do
    order="old new"; [ $((round % 2)) -eq 1 ] || order="new old"
    for name in $order; do time_list "$name" "$round"; time_echo "$name" "$round"; time_focus "$name" "$round"; done
done
