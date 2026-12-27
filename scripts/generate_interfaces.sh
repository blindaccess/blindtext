#!/usr/bin/env bash
# regenerates the code in crates/infrastructure_atspi/src/generado from the interface XML files.
set -euo pipefail
root=$(git rev-parse --show-toplevel)
cd "$root"
mkdir -p crates/infrastructure_atspi/src/generated
cargo run --quiet -p interface_generator -- \
  crates/infrastructure_atspi/src/generated interfaces/atspi interfaces/wayland
