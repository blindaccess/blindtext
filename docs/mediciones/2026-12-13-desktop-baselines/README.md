# Desktop latency scenarios in Debian

Unless stated otherwise, measurements used Debian VM 201 on the
Intel Core i5-1240P with four cores, a CPU limit of two, and a
release build of BlindText 1.3.15. The speech tests used the private
PipeWire 1.6.11 monitor and eSpeak NG.
CPU allocation and software and build.

## Idle before a focus change

The GTK3 scenario timed Tab from Departure gate to Arrival gate
after ten seconds without an audible frame on the null-sink monitor.
With Insert, the monitor was quiet for 10.014 s and speech began
23.87 ms after Tab. With Caps Lock, it was quiet for 10.005 s and
speech began 11.42 ms after Tab. Each profile contributed one
behavior sample. Insert and Caps Lock.

## Accessibility round trips

On Sway headless, BlindText ran `Accessible.GetRole` on the same
GTK3 root over the accessibility bus and over the application's
direct connection. The diagnostic warmed each route with one call
and timed 1,000 sequential round trips per route.

- Accessibility bus. Median 54 µs, p99 84 µs, maximum 2,060 µs.
- Direct connection. Median 35 µs, p99 50 µs, maximum 1,733 µs.

The first GNOME launch returned an unresponsive application and
zero timed calls. The Sway run used the installed Debian AT-SPI
2.56.2 stack. GNOME discovery and
Sway diagnostic and registry.

To repeat the Sway run, use the disposable Sway accessibility test
with GTK 3 and invoke the tree diagnostic from inside its session
after inspecting the GTK3 window. Hold the verification lock and
set `checkout` to the source tree. Set `DIRECT_READER` to the release
binary and export it into the launcher.

```sh
sed -e 's/\.py" 4 15 /.py" 3 15 /' -e 's/prueba blindtext gtk4/prueba blindtext gtk3/' \
    -e '/^WRAPPER$/i\timeout 12s "$DIRECT_READER" diagnostico arbol --viajes 1000 --segundos 1 >"$SWAY_TEST_OUTPUT/round-trips.txt"' \
    "$checkout/docs/reanudacion/2026-12-13/sway-session/test-sway-accessibility.sh" \
    >"$output/sway-round-trips.sh"
bash "$output/sway-round-trips.sh" "$checkout" "$output"
```

## Orca focus calls

Orca 51.1 used Speech Dispatcher and eSpeak NG in the same GTK3
dialog as the Tab scenario. The isolated bus disabled direct
connections so `dbus-monitor` could see requests. Each window
started at the positive AT-SPI focus signal and ran until 1.4 s
after Tab. The monitor attributed senders to the Orca process and
counted both all bus calls and the calls addressed to the GTK3
provider.

- GTK3 provider calls were 51, 51, 49, and 49 in both profiles.
- All bus calls were 1,415, 51, 49, and 49 with Insert. They were
  244, 51, 49, and 49 with Caps Lock. The first focus included
  additional traffic to destinations other than GTK3.

Insert, Caps Lock, and
capture script.

The same capture gives four Tab-to-audio samples per profile.
The spoken button order bounds the audio lookup after each Tab.
Insert ranged from 33.47 to 58.16 ms and Caps Lock ranged from
34.20 to 58.12 ms.
Insert samples and
Caps Lock samples.

## Sustained Down Arrow

The GTK4 list received 30 Down Arrow presses at 30.08 per second.
The reader reached row 31. The final key took 15.82 ms from reader
arrival to the audible frame. Of the 60 orders taken by the speech
worker for the 30 row focuses, 29 yielded no PCM. Twenty-nine row
focuses had an audible frame. There were zero queue-full rejections,
and the continuation counter peaked at 960 samples when a
continuation first produced PCM. The publication and dequeue marks show at most one pending order
at each key arrival and a peak of two after publication. The worker
discarded 29 orders before synthesis. Every order that reached
synthesis produced PCM. The behavior run announced rows 2 through 31
in order with Insert and with Caps Lock. This credits `f01.035`.
Depth, synthesis, and both profile recordings.
