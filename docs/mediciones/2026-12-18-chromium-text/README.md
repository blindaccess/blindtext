# Opening a 6.3 MB plain text document in Chromium (f22.022)

Debian 13.8, Chromium 156.0.8078.149, Orca 48.1 and BlindText release
from 700a051c ran with four cores, a two-CPU limit and affinity 0–7.
The release binary had SHA-256
`c34a6ca78974f55490dff4cba0def040bb713e2d81fb052242542ebddd07f63a`.
These are individual observations per modifier. They do not establish
typical performance.

## Procedure

Run measure-text-file.sh
under the VM lock with the repository, an empty directory, insert or
caps, blindtext or orca, and the release binary. Enter opens the local
journey.txt link. The 6,300,026 bytes comprise a unique opening line
and 100,000 numbered lines. A private bus monitor records headers
only. The driver waits 60 seconds before asking for text, then allows
ten seconds for speech. In the large directories the request was Down
for BlindText and Ctrl+Home for Orca. TEXT_HOME=1 selects Ctrl+Home
for BlindText too.

Run analyze-text-file.py
with each output directory. The startup LoadComplete identifies the
browser's sender. Times in result.json are milliseconds relative to
Enter. BlindText's speech journal has no timestamps. Orca's orders
use the guest's UTC clock converted to monotonic time. The original
keyboard and PCM segment records permit separate timing checks.
The first sound after Enter includes key echo and cannot establish
presentation of the document.

## Results

Neither reader automatically spoke the opening line within 60 seconds.
The monitor saw no LoadComplete from the startup sender for the second
document in that interval. Orca ordered the document role at 2,768 ms
with Insert and 2,691 ms with Caps Lock. The role alone does not
demonstrate access to the text.

- Orca Insert ordered the opening line
  160.8 ms after Ctrl+Home. The first subsequent PCM started at 174.6 ms.
- Orca Caps Lock ordered it at 421.0 ms.
  The first subsequent PCM started at 436.5 ms.
- Down produced neither text nor PCM during the ten-second observation
  window in BlindText Insert or
  BlindText Caps Lock.
- Repeating with Ctrl+Home also yielded no text or PCM before exit
  with BlindText Insert and
  BlindText Caps Lock.

The observed result for BlindText is a timeout. Reporting the key echo
as a successful read would understate the problem. The Orca request
times exclude the scheduled minute before Ctrl+Home. The first PCM
after the opening line order is a timing observation. It has not been
matched to a synthesized reference. The header counts do not establish
that event traffic caused the missing speech.

## Smaller control

Repeat with TEXT_LINES=10000 TEXT_WAIT_MS=12000 TEXT_HOME=1 to measure
the same link and Ctrl+Home on 630,026 bytes. The control separates a
missing load signal from a missing response to a reading command.

- BlindText Insert received
  LoadComplete at 878.5 ms. The spoken load notice started at 1,799.6 ms.
- BlindText Caps Lock received it
  at 886.0 ms. The spoken load notice started at 1,820.5 ms.
- Orca Insert received the first
  LoadComplete at 899.6 ms. The first PCM after the opening line
  order started 138.0 ms after Ctrl+Home.
- Orca Caps Lock received the first
  LoadComplete at 888.7 ms. PCM started 128.4 ms after Ctrl+Home.

BlindText again produced no line within ten seconds of Ctrl+Home.
For its load notice, scripts/correlate-phrase.py matched the first
480 ms of “Documento cargado” in the four seconds after Enter.
Both correlations were 0.761. Insert began at 883520628996 ns and
Caps Lock at 985313645898 ns on their respective keyboard clocks.
The reference allocation was restored
to eight cores with no limit after measurement.
