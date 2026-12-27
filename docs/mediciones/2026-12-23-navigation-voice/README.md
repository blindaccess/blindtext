# A medium neural voice for navigation

Evidence for f12.042. VM 201, Debian 13, four CPUs limited to two on the
i5-1240P, ONNX Runtime 1.31.1, two inference threads, release build.

The mixed voice reads with `es_AR-daniela-high` and navigates with
`es_MX-ald-medium`. The time goes from the order to the first PCM in the
reader's hands, which began with a short silence until
[decision 0130](../../decisiones/0130-daniela-measures-her-pace.md). It
includes the phonemes from eSpeak and the change of
thread. Each kind has 102 orders of six phrases in turn, so the phrase
cache never answers. The target is 60 ms at p95.

Two runs:

- Letter: p50 16.7 and 16.4, p95 21.0 and 19.7, p99 22.2 and 20.7 ms.
- Name of a control: p50 24.1 and 24.1, p95 28.5 and 28.8, p99 28.9 and
  31.4 ms.
- Line of about 60 characters: p50 53.4 and 51.3, p95 56.5 and 55.7,
  p99 59.5 and 59.4 ms.

The high voice took 77 to 140 ms at p95 for the same work
([comparison](../2026-12-22-voice-quality/README.md)).

- Run 1 and run 2.
- Repeat with `BLINDTEXT_NAVIGATION_VOICE=FOLDER cargo test --release
  -p infrastructure_speech --test engine_mixed_navigation -- --nocapture`.
