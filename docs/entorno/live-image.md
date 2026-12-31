# Debian live image with spoken startup

The staging script prepares a Debian 13 amd64 live-build configuration
using an unpacked BlindText Debian release archive. The generic reader
executable keeps the image usable on CPUs without AVX2. The image uses
GNOME, PipeWire and eSpeak with no neural model download needed at boot.

## Prepare and build

From the worktree, stage into a directory that does not yet exist.

```sh
scripts/prepare-live-image.sh /path/to/blindtext-debian-archive /path/to/live-build-work
```

Staging is available on macOS. It copies the archive's generic binary
and service unit without running either. On Debian 13 amd64, install
the `live-build` package, then run the generated `build-live-image.sh`
from the new directory. It configures a hybrid ISO and starts the
distribution build. The package manager will need access to the Debian
package repositories.

## Spoken session

The image's GSettings defaults enable screen reading and toolkit
accessibility. The live user's skeleton contains the conditional
GNOME startup entry and hides Orca's duplicate entry for that user.
The user service runs the same reader and lifecycle policy as the
archive, using the system-installed executable. If startup fails,
the live entry stops the restart attempt and starts Orca. The image
includes Speech Dispatcher and its eSpeak NG module for that fallback.
The GDM greeter is another account, with an entry of its own: it starts BlindText first, and Orca only if
BlindText fails. To check an image, look at which reader has the keyboard in the greeter after a normal
start, and again after making the reader fail.

The live entry submits one start job and waits for the reader to end.
A clean exit returns to GNOME. The image gives a start job 20 seconds
and the reader 15 seconds to report readiness. A stopped reader has
three seconds to exit before systemd can kill it. The service can
start three times per minute, allowing recovery from an isolated
crash before falling back to Orca after repeated failures.
[systemctl wait](https://www.freedesktop.org/software/systemd/man/latest/systemctl.html#--wait)
and [unit limits](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#JobTimeoutSec=).

## Verification still required

Boot the completed image in a private test environment and confirm that
the live GNOME session logs in and speaks without keyboard intervention.
Verify both modifier profiles, the accessibility toggle, the fallback
when the reader fails to start, and a clean shutdown. Repeat on the
physical notebook to check audio and the generic executable. The staging
and mocked handoff passed on macOS, but live-build, ISO boot and real
speech are pending verification in the VM for f39.012.
