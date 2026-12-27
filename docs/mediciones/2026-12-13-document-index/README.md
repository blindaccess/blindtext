# Structural jumps and first web review

The fixture contains 10,000 HTML elements. Firefox and Chromium
expose different AT-SPI trees for the same page. The jump scenario
presses H 12 times after allowing discovery to settle. Each reader
must announce the same headings in order. The reload scenario requests
review immediately after the browser's AT-SPI load-complete signal
and confirms the first line by reading it again.
Harness and fixture.

The tests used a private GNOME Wayland session, a PipeWire null sink,
and the Debian VM on the Intel Core i5-1240P host.
CPU configuration and software and binaries.

Calls are recorded from each structural key up to its first PCM on
the monitor. That counts calls sent to the browser in the measured
window. The overall warm-up traffic occurs before these windows.
Each jump series contains 12 samples. Percentiles use nearest rank.

Orca echoed the H key before announcing the heading. Its heading
orders in the debug trace bound the PCM lookup so the key echo does
not count as heading audio. The comparison was recalculated from the
existing captures and D-Bus timestamps.

## Chromium

- Insert. BlindText p50 8.10 ms, maximum 19.10 ms, 0 provider calls across all 12 jumps. Orca p50 213.09 ms, maximum 224.23 ms, 2984 provider calls across all 12 jumps.
- Caps Lock. BlindText p50 5.97 ms, maximum 16.46 ms, 0 provider calls across all 12 jumps. Orca p50 215.23 ms, maximum 226.01 ms, 2984 provider calls across all 12 jumps.

Reload-to-review audio in Chromium was measured once per reader key and build.

- Insert. The previous build took 237.85 ms. The candidate took 145.44 ms.
- Caps Lock. The previous build took 236.42 ms. The candidate took 126.74 ms.

## Firefox

With Insert on the same fixture, Firefox reached browse mode. Each of
the 12 heading keys sent a provider Collection request and the reader
announced a boundary. No heading latency was counted, and further
large-page Firefox runs were suspended.
Speech and requests.

The reference captures predate a correction to expanded review that
removes duplicate offscreen heading text. That correction applies
when selecting the remaining text sources after the nearby review
is ready. The tested VM returned to eight cores and no CPU limit.

## Phrase-matched rerun

The first series above used the first audible span after the review
key. A load announcement can also occupy that window. The new
analysis matches the PCM to the review activation phrase. It verifies
the reviewed line and that the review closes. The runs used the
release baseline at `86b93e20` and the release candidate at
`c1fc0d14`, with four cores and a CPU limit of two.
Builds and versions and
CPU configuration.

Each result below comes from one reload.

- Chromium with Insert. Baseline 191.62 ms, candidate 205.45 ms.
- Chromium with Caps Lock. Baseline 187.98 ms, candidate 190.15 ms.
- Firefox with Insert. Candidate 129.06 ms.
- Firefox with Caps Lock. The reader spoke the expected sequence, and
  the recording yielded a correlation below the acceptance threshold.
  Speech and
  correlation.

Chromium also read Station 04 once at the expanded location with both
keys. These runs and the complete gate on `c1fc0d14` credit
`f21.047`. Capture results and
Debian gate.

## Provider cooldown rerun

The baseline and the diagnostic build both received Firefox's heading
reference through Collection. The diagnostic traversal had marked its
index partial by the time of the first heading key. The cooldown
change in `ef5040cf` retries the same metadata request after the
provider resumes answering. Discovery replies
and document revisions.

In Firefox with Insert, BlindText completed all 12 jumps with a
14.80 ms median and a 19.43 ms maximum. It sent zero provider calls
between the keys and the corresponding audio. Orca recorded a
212.36 ms median, a 225.40 ms maximum, and 2,499 calls across the
same headings. The expanded review also spoke Station 04 once.
Insert runs.

The Caps Lock run still spoke the structural boundary for all 12
headings. The capture showed only five child-list calls before the
Collection fallback. The next candidate uses the provider's ceiling
for child lists during background discovery. Caps Lock speech and calls.

## Provider ceiling rerun

The release build from `925baa7c` ran on the same 10,000-element page
with VM 201 at four cores and a CPU limit of two. Each BlindText run
spoke Stations 01 through 12 in order. All 48 key-to-audio windows
contained zero calls to the browser. These are nearest-rank medians
and maxima over 12 jumps per run.

- Firefox with Insert. Median 13.76 ms, maximum 23.01 ms.
- Firefox with Caps Lock. Median 11.01 ms, maximum 22.24 ms.
- Chromium with Insert. Median 11.18 ms, maximum 19.60 ms.
- Chromium with Caps Lock. Median 10.34 ms, maximum 21.31 ms.
- Orca in Firefox with Caps Lock. Median 214.53 ms, maximum 225.29 ms,
  and 2,488 browser calls across the 12 jumps.

The earlier Firefox Caps Lock comparison with Orca spoke Stations 02
through 13. The assertion rejected the one-heading offset. The rerun
used the same fixture and required Stations 01 through 12. The
speech orders and keyboard times matched for every heading. The
earlier capture does not establish what moved the starting caret.
Versions, script statuses, speech, and timing.

## Firefox follow-up

Firefox spoke Stations 01 through 12 with the same BlindText release
in both profiles. All 24 jumps sent zero provider calls before
speech. With Insert, the median was 15.62 ms and the maximum was
22.33 ms. With Caps Lock, the median was 9.18 ms and the maximum was
22.20 ms. Insert and
Caps Lock.

Orca with Insert spoke the same 12 headings with a median of 211.80
ms, a maximum of 224.68 ms, and 2,482 provider calls. The Caps Lock
trace reproduced the shifted sequence. After the load-complete
event, Orca entered Say All and moved past Station 01. Its focus
was already on a paragraph when the first H arrived.
Insert and
page-load trace.

Ctrl+Home after warm-up put Orca back at the start of the document.
Both profiles then spoke Stations 01 through 12. The Caps Lock
run crossed the guest's initial clock synchronization, which shifted
wall time by about 717 ms after the fixture recorded its offset.
Its speech order passed. Its timing and provider-call figures
use the stale offset. Insert reset
and Caps Lock clock record.
