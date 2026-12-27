# Orca with Spiel and Piper

Date: 2026-12-24. Point `f01.017`, which asks to compare with Orca, and with
Spiel and Piper if they are available.

## Orca

The scenarios with Orca, Speech Dispatcher and eSpeak are measured and
credited in `f01.016`. [Desktop](../2026-12-13-orca-desktop/README.md) and
[reference archive](../2026-12-14-reference-baseline/README.md).

## Spiel

It is not available as something to install. Checked on 2026-12-23:

- Debian 13 and Fedora 45 have no package of `libspiel` or of a Spiel
  provider for Piper.
- Flathub does not publish the Piper provider.
- The project publishes source code only: the library, the provider and the
  recipes to build a Flatpak.

A build of our own would measure a set of programs that no user of these
distributions has. The point is closed as not available. It is worth
repeating when a distribution adopts Spiel.
