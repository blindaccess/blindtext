# 0125. A key does not cut its own answer

Date: 2026-12-24.

## Context

The series of a thousand samples found two ways in which the reader cut the
phrase that the user was waiting for:

- A key cuts the voice as soon as its notice arrives. The notice and the
  focus that the key moves come from different programs, so the focus can
  arrive first. The late notice then silenced the answer to its own key: 1
  of 1,024 rows of a GTK4 list, and 18 of 60 when the input thread had no
  processor time.
- An application can report a change after the focus that brings it. GTK4
  selects a row after focusing it, and a text field selects its text as it
  takes the focus. Each change opened its own announcement and cut the name.
  In 343 of 1,024 rows "seleccionado" silenced the row, and Tab into a
  filled field said the text without the name of the field.

The keyboard monitor does not give the time of each key, so the notice and
the focus cannot be put in order.

## Decision

- A key whose notice arrives up to 20 ms after an announcement opened does
  not cut it. Nobody reacts that fast. Each announcement takes one key at
  most, and the next one cuts.
- Control and the other modifiers never answer anything, so Control always
  silences.
- The key keeps the rest of its work: echo, terminal, edition and commands.
- A change of state or selection that comes within one second of the focus,
  with no later key waiting for its effect, goes after the name instead of
  cutting it.
- After that second, or with a later key, the change is its own announcement
  and cuts, as before.

Waiting for the late changes before saying the focus was discarded, because
every focus would pay for it.

## Consequences

- If another key falls by chance in those 20 ms, the phrase before it goes
  on until the answer of that key, which cuts it.
- "Seleccionado" can sound after the position of a row instead of before.
- Evidence.
