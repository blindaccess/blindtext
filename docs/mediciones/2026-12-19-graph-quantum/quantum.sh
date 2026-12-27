#!/usr/bin/env bash
set -euo pipefail

# Keep the client properties inside a disposable server.
if [[ ${1:-} != internal ]]; then
    exec scripts/audio-null.sh -- bash "$(realpath "$0")" internal
fi
: "${BLINDTEXT_PIPEWIRE_PID:?}"
wireplumber >/dev/null 2>&1 &
manager=$!
trap 'kill "$manager" "${peer:-}" "${client:-}" 2>/dev/null || true; wait || true' EXIT
sleep 2

# Keep one unrelated playback stream running while another comes and goes.
play() {
    exec pw-cat -p --raw --rate 48000 --channels 2 --format s16 \
        --target blindtext.audio.nulo --latency "${3:-1024}" \
        --properties "{ node.name = $1 $2 }" - < /dev/zero
}

# Observe the driver's actual quantum separately from each client's request.
snapshot() {
    sleep 1
    echo "stage $1 ${3:-0}"
    local rows
    rows=$(timeout 8 pw-top -b -n 2 | grep -E '^R .* (blindtext[.]audio[.]nulo|quantum[.])')
    printf '%s\n' "$rows"
    awk -v expected="$2" -v requested="${3:-0}" '
        $NF == "blindtext.audio.nulo" && $3 == expected && $4 == 48000 { driver = 1 }
        $NF == "quantum.peer" && $3 == 1024 { peer = 1 }
        $NF == "quantum.client" && $3 == requested { client = 1 }
        END { exit !driver || !peer || (requested && !client) }
    ' <<< "$rows"
}

play quantum.peer "" &
peer=$!
snapshot baseline 1024
for frames in 64 128 256; do
    # Compare a latency request with a forced quantum on the same graph.
    play quantum.client "" "$frames" &
    client=$!
    snapshot requested 1024 "$frames"
    kill "$client"
    wait "$client" || true
    unset client
    play quantum.client "node.force-quantum = $frames" "$frames" &
    client=$!
    snapshot forced "$frames" "$frames"
    kill "$client"
    wait "$client" || true
    unset client
    snapshot restored 1024
done
