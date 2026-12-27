# Down in a long Chromium document (f22.018)

Debian 13.8 ran Chromium 156.0.8078.149 with BlindText release and
Orca 48.1 (AT-SPI 2.56.2). VM 201 used four cores, a two-CPU limit
and affinity 0–7. The release executable had SHA-256
`b73f4d5d0fb0856da0c94ca388478836958cb0c370460d6ca6b4c70e2134114e`.
The Rust and script changes relative to 8a8d31a5 matched 49a884af.

Run measure-document-index.sh
with the repository, a fresh output directory, insert or caps, chromium,
blindtext or orca, and arrows. Leave INDEX_LARGE_PAGE unset. The page
has 1,000 paragraphs after an autofocus button. BlindText enters flat
review and Orca returns to the beginning. After warm-up, twelve Down
presses spaced 1.8 seconds apart must speak stations 01 through 12 in
order. Each index.json reports milliseconds from key injection to the
first PCM segment. For Orca the segment must follow the station speech
order to exclude key echo.

- Insert median and maximum were 13.67 and 22.40 ms for BlindText,
  77.56 and 83.81 ms for Orca.
- Caps Lock median and maximum were 10.59 and 18.87 ms for BlindText,
  72.09 and 93.73 ms for Orca.
- The bus monitor observed no calls to the document provider between
  Down and PCM for BlindText. It counted 2,733 for Orca with Insert
  and 2,790 with Caps Lock.

These small samples describe navigation after loading. The interrupted
round left all four captures on Debian. On December 18 the analyzer
from 49a884af rechecked the original speech, keyboard, clock, bus and
PCM records under the shared lock. All four passed, including the
expanded Spanish numbers in the Insert recording.

## Larger page boundary

With INDEX_LARGE_PAGE=1 the 9,994-paragraph Insert run announced the
review boundary on every Down.
No latency from that run enters the comparison. Navigation at that
size remains unresolved.
