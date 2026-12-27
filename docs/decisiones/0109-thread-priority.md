# 0109. Thread priority through RealtimeKit and the portal

Date: 2026-12-21. Points `f09.029`, `f09.030` and `f09.032`.

## Context

The reader ran at the same priority as any other program. On Debian 13
with GNOME the `PipeWire` client library reported real time for the
reader's audio thread, but its request never reached `RealtimeKit` and
the thread stayed at normal priority.

## Decision

- After startup a helper thread asks for nice level -11 for the core
  and the voice workers. The reader never waits for the reply.
- The audio callback thread asks for real time at priority 10 when it
  still has a normal policy. Its limit is 200 ms without blocking.
- Outside a sandbox the request goes to `RealtimeKit`. Inside one,
  detected by `/.flatpak-info`, it goes to the portal's `Realtime`
  interface, which translates the process and thread numbers.
- The bus and keyboard threads keep their 100 µs slice instead. The
  service grants few threads per user and the audio server needs some.
  The kernel resets that slice in every thread a raised one creates,
  so the reader requests it again after it reopens a source.
- On hybrid processors the core and the voice stay on performance
  cores. An explicit `--cpu-nucleo` still accepts any allowed CPU.
- When the service refuses, the reader prints one notice and goes on.

## Discarded

- Real time for the voice. The kernel kills a process whose real-time
  thread exhausts its limit, and one synthesis can exceed 200 ms.
- Raising every bus thread. It exhausted the service's allowance.

## Undo

Remove the `ThreadPriority::start` call in `execution.rs`.
