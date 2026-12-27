# 0112. Keep epoll for the D-Bus connection

Date: 2026-12-22. Point `f02.034`.

## Context

The plan asks to adopt `io_uring` with multishot receive only if it wins
clearly over `epoll`.

## Decision

Keep `epoll`. In the
[measurement](../mediciones/2026-12-21-io-uring/README.md) `io_uring`
used the same processor time, and its p99 was not better.

## Consequences

- The service keeps blocking `io_uring_setup`, which would otherwise have
  to be allowed.
- Repeat the measurement if a future kernel wakes the thread for less.
