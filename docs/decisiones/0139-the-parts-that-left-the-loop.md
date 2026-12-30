# 0139. The parts that left the loop

Date: 2026-12-30. It goes on from [0136](0136-the-reader-loop-is-taken-apart.md) and
[0137](0137-where-each-part-of-the-reader-goes.md).

## Decision

- What decides with a state of its own is in `application_layer`, and the loop keeps the questions, the voice and the
  order. A part that has to choose what to ask answers with a turn, such as `LinkTurn` or `InsistenceTurn`.
- What only reads the mirror, without asking anybody, goes to `application_layer::known_objects` and not to the loop.
- A part with more than ten public methods is two parts. The cursor has three: `CursorMoves`, `TextArrival` and
  `Insistence`.
- The objects that the tests of several crates need are in `accessible_mirror::test_objects`, behind a feature that only
  the tests turn on.

## The parts

- `terminal_output`: what a terminal writes, joined in bursts, without the echo of the keys.
- `cursor_moves`: which movement of the cursor answers which key, and when a place is asked again.
- `page_load`: whether the end of a load is said.
- `lock_keys`, `held_speech`, `window_notice`, `minimized_window`, `chosen_link` and `shell_overview`.
- `focus_card`, `spoken_states` and `table_changes`: what was said, to say only what is new.
- `idle_wait`: how long the loop sleeps, and when the last sound has ended.
- `reading_place`, `chosen_item`, `object_announcements`, `review_changes`, `web_context`, `cut_text` and `mirror_hits`.
- `live_regions::sources` and `live_regions::permissions`: what a page changes, and what of it can be said.
- `known_objects`: ancestry, position in a group, logical parent, privacy, text fields, status bar, web data and the
  objects of GNOME Shell.

## Names

- `ReaderLoop` has `cursor_text`, `causes`, `events`, `path`, `marker` and `idle_wait`. The path of an object is `path`,
  because it is not the one of a file.
- `Role`, `State` and `Relation` are declared once, with their number. The two ways of converting come from there.

## What stays in the loop

- What sends a question and collects its answer. A question belongs to an adapter, and moving it would need a port for
  each type of question.
- What writes the phrases, because the loop is the presentation.
- `Box<dyn Error>` is only in the program and in the tests, as [0138](0138-speed-errors-and-closing-guides.md) says.

- `ReaderLoop` went from 29.219 lines in 156 files to 23.973 in 139, but it still has 666 methods. Most of them ask,
  collect or speak, and any of them can reach every field.

## What is next

- The commands and the review could be types of their own, which receive the applications and the voice and not the
  whole loop. That is what would really cut the number of methods.

- The frozen list has 356 entries, none of the loop nor of `application_layer`. Most are of the end to end tests, D-Bus,
  the keyboard of Wayland and PipeWire.
- `input_value`, `spoken_text` and `current_status` are still the names of many local variables.
- Many scripts still have names in Spanish.
