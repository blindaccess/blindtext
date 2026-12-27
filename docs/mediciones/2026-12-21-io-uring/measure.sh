#!/usr/bin/env bash
# Alternate the three methods with single messages and with bursts of 64.
# Use: measure.sh RECEIVE_BINARY ROUNDS
set -euo pipefail
for _ in $(seq "$2"); do
  for method in poll epoll uring; do timeout 20 "$1" "$method" 3000 1 1000; done
  for method in poll epoll uring; do timeout 20 "$1" "$method" 64000 64 1000; done
done
