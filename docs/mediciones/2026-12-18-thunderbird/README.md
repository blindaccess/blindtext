# Thunderbird message navigation against Orca

The [Firefox heading comparison](../2026-12-14-reference-baseline/README.md#firefox-heading-jumps)
covers browser navigation for f23.010. These runs add message reading
in Thunderbird 153.9.0esr on Debian 13.8. The release executable at
b09779b1 and Orca 51.1 used the same local AT-SPI prefix, isolated
PipeWire output and virtual keyboard. VM 201 had four cores, a two-CPU
limit and affinity 0–7. Reference and checksums
include both the system and local AT-SPI version queries.

## From Down to the first PCM segment

Each reader opened the second message in a private offline account.
Ctrl+Home returned to the beginning before twelve Down presses spaced
2.2 seconds apart. Each run spoke Station 01 through Station 12 in order.

- Insert median and maximum in milliseconds were 9.19 and 18.76 for
  BlindText and 57.22 and 70.27
  for Orca.
- Caps Lock median and maximum were 13.87 and 22.63 for
  BlindText and 56.04 and 66.26
  for Orca.

The sample covers navigation after opening a short plain text message.
It does not measure opening the message, the voice reaching a physical
speaker or interactive HTML mail. An initial system-prefix run could
not start Orca because its keyboard schema was missing. Both readers
were rerun under the local prefix. The initial run is excluded.

## Reproduction

Run measure-mail.sh
with bash under the VM lock. Pass the worktree, an empty output directory,
insert or caps, blindtext or orca, the unpacked Thunderbird binary and
the release reader binary. The script shares the offline account with
the behavior test and the private Orca launcher with the Firefox test.

The analyzer
takes the worktree, a copy of a result directory, profile and reader.
It checks the spoken sequence, excludes overlapping segments and
requires audio within 1.3 seconds. For Orca it uses only audio after
the corresponding speech order. The archived speech excerpt, clock
offset, injected keys and PCM spans reproduced every JSON result on
Debian. Maximum absolute wall clock drift was below 9 microseconds.
The guest returned to eight cores and no CPU limit before the gate.
