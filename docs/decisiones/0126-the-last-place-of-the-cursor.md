# 0126. The reader says the last place of the cursor

Date: 2026-12-24.

## Context

The series of a thousand lines in VS Code left 2 keys without an answer, and
61 on the physical laptop. The arrows failed in slow or busy editors in four
ways:

- A key was worth 250 ms, for one movement. A later movement said nothing.
- The text of the line had the short deadline of a focus, between 20 and
  250 ms. A busy editor answers after it, and the answer was thrown away.
- A change with more than 4 kB of text did not fit in the channel. The
  reader then distrusted all it knew about the application, and refused to
  read the line until it asked again. VS Code sends such a change every 500
  lines, when it changes the page of its editor.
- Each movement cancelled the request before it and sent another. The
  application answers all of them in order, so the last line waited behind
  thousands of them.

## Decision

- A navigation key owns the first movement of the next 5 seconds, and those
  that follow with less than a second between them, up to 5 seconds after
  the key. While it is held, it has no limit. The same place is read once.
- Any other key ends the wait and cancels the request, because its own
  answer comes next.
- There is only one request at a time. If the cursor moves again before the
  answer, that answer is thrown away and the last place is asked for.
- The text of a line has 5 seconds, like the other texts that the user asks
  for.
- A change of text or an announcement that does not fit keeps its two ends,
  up to 3.5 kB. A long property arrives without its value, and only that
  property is asked for again.
- A terminal moves its cursor by itself while its program draws. There each
  key owns one movement and what comes 60 ms after it, or all of them while
  the key is held for more than 200 ms.
- What a terminal writes is not said when the line of its cursor has just
  said it, as with the history of a shell. What arrives 100 ms after the
  line, or after another key, is always said.
- A text whose reply does not fit in a direct connection is asked for again
  through the bus.

Accepting one movement for each key everywhere was discarded, because an
editor that replaces its text moves the cursor twice, and the reader said
the first place. Following the cursor of a terminal like the one of an
editor was discarded too: an assistant that draws ten times a second made
the reader repeat the line 50 times after one key.

## Consequences

- The keypad arrows without Num Lock also read. They were ignored.
- If a program that moves its cursor by itself is not a terminal, the reader
  can follow it for 5 seconds after an arrow.
- The middle of a long change is not kept. Nobody listens to it whole, and
  reading the text again gives it.
- Evidence.
