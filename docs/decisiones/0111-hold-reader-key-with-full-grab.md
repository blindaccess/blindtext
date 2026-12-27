# 0111. Grab the whole keyboard while a reader key is held

Date: 2026-12-22. Point `f08.016`. Replaces decision 0068.

## Context

Decision 0068 stopped asking for keypad Insert because GNOME 48 left the
applications without keys. The cause was unknown.

Mutter 48.7 remembers each grabbed modifier that is down. If the key
repeats and is then released, Mutter returns before it forgets the key.
From there it grabs every key until that modifier is pressed again. The
same happens when number lock or Shift changes the symbol of keypad
Insert before its release. Ordinary Insert has the same defect.

## Decision

- Insert stays a grabbed modifier until its first repetition. Then the
  reader grabs the whole keyboard and takes the modifiers out of the
  table, so Mutter processes the release normally.
- Keypad Insert is a grabbed keystroke, never a modifier. Pressing it
  grabs the whole keyboard until its key code is released.
- Keypad Insert accompanies Insert in every preference that includes it.
- The capture is renewed every two seconds. After 60 seconds without any
  key event the reader returns the keyboard, in case a release is lost.

## Consequences

- Pressing keypad Insert twice does not send it to the application.
- A key typed within the round trip after pressing keypad Insert could
  reach the application. Letters sent 3 ms later did not.

Evidence.
