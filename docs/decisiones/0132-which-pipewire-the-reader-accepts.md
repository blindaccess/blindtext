# 0132. Which PipeWire the reader accepts, and when it leaves it

Date: 2026-12-25.

## Context

The reader loads the PipeWire library when it starts. It accepted the versions
1.4 and 1.6 only. With a newer one it ended, the user service started it
again, and the user never had a voice. It used the card directly only when the
library or the server was missing. A silence that the mixer had saved also
came back at each start, and the reader spoke without sound.

## Decision

- The reader accepts PipeWire 1.4 and every later 1.x version. PipeWire keeps
  the interface of this library inside version 1, and the reader checks each
  symbol when it loads.
- If PipeWire cannot serve the reader, the reader plays straight on the card.
  This covers another main version, a missing symbol and a configuration
  without the parts that the reader needs. A temporary failure still ends the
  reader, as in decision [0097](0097-salida-ante-perdida-pipewire.md).
- The stream asks the session not to restore its saved volume and mute
  (`state.restore-props`).

## Consequences

- An update of the distribution does not leave the user without a voice.
- The volume of the reader in the mixer returns to its usual level at each
  start. The volume of the system and the preferences of the reader are kept.
- The direct output has been tested without a card only
  (startup without a server).
  The virtual machine has none.
