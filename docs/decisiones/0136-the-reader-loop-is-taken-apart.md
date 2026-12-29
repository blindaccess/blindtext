# 0136. The reader loop is taken apart

Date: 2026-12-28.

## Why

- `startup_layer` should only put the pieces together, and it holds the rules of the reader. `ReaderLoop` has 45 fields
  and 31 more of commands, and its methods are in about a hundred files. Any of them can change the state of another.
- Many of the faults that the audits found are of one kind: something was asked, the user moved meanwhile, and the
  answer was said anyway. That is hard to see when the state and the bus are together.

## Decision

- A piece that decides goes to `application_layer`, with its own private state. It does not know the bus, the voice
  or the clock: what it needs to know comes as arguments, the time too.
- A piece answers with what has to be done, and the loop does it. So its tests need no bus, no voice and no wait.
- What the piece has to know about the user goes in one value, such as `UserPlace`, which the loop builds once.
- The loop keeps the order of the sources, the calls to the bus and to the voice, and the counters.
- Words that both sides use, such as `WebPlace`, live in `domain`.
- Nothing is rewritten at once. Each step moves one piece and leaves what is heard as it was: first its tests, then
  the move. A step that also corrects something says so.
- What already is apart and small stays where it is. A piece is not moved only to have fewer lines in the loop.

## Order

- What waits for the voice: `application_layer::waiting_speech`.
- Reading everything, in documents and in pages: `application_layer::continuous_reading`.
- The selection: `application_layer::selection_watch`.
- Progress bars: `application_layer::progress_watch`.
- Live regions: `application_layer::live_regions`. It has what is new in a text, the order of the phrases, what was
  said last and the page of the user. The questions of each change and what is read from the mirror stay in the loop.
- `ReferenceObject` and `ObjectAddress`, how an application names an object, are in `domain`.
- What was last said of the focus, and the window that the user left: `application_layer::spoken_focus`.
- The letters that the user types, from their key to what the application wrote: `application_layer::typed_letters`.
- What a key erased, cut or pasted: `application_layer::text_edits`.
- When to ask again for the object that has the focus: `application_layer::focus_questions`.
- What is around the focus, and what of it the user knows: `application_layer::spoken_focus::ancestors`. The loop
  had it in four loose fields.
- The controls that an empty panel hides: `application_layer::hidden_controls`.
- Whether an object that may have the focus really has it: `application_layer::focus_confirmation`.
- The notices of the desktop that wait and the last ones: `application_layer::desktop_notices`.
- The application that the switcher chooses: `application_layer::switcher_choice`.
- What the user has not started to hear of the last orders: `application_layer::awaited_sound`.
- Which window is prepared before its focus: `application_layer::prepared_windows`.
- Modules that already knew nothing of the bus and were only in the wrong layer: `two_times`, `pending_phrase`,
  `overload`, `spoken_memory`, `navigation_keys`, `web_mode` and `keyboard_retry`.
- `AnnouncementMemory` only holds the memory of each source, and has its own file.

## What stays, and what is next

- Reading the mirror stays in the loop: what an object is, whether it is public and what is around it.
- The active descendant stays in the loop: its only state is one identifier, and the rest reads the mirror.
- What stays in the loop is grouped by who uses it: `Writing`, `FocusDetails` and `Prewarm` hold what were twelve
  loose fields.
- Next, the ports: the mirror, the voice and the keyboard.

## Names

- The code in Rust is in English: its names, its comments, the names that the comments mention, and the options of
  its examples. Every constructor is `new`. The translation of 2026-12 had called them `new_item`, `new_instance`,
  `new_items` and `new_entries` to keep each name apart.
- The old options in Spanish of the command line still work, for whoever has them written somewhere.
- What the reader says and prints stays in the language of the user.
- The glossary of that translation stays as it was, because the frozen debt is read with it. The functions whose
  names it could not follow no longer pass the limits, so they left the list.
- Many scripts still have names in Spanish, `scripts/estandar_global` among them. They are next.
- General names such as `input_value`, `spoken_text` or `startup_state` are changed with the piece that uses them.

## Crates without code

- `presentation`, `infrastructure_braille`, `infrastructure_console`, `infrastructure_math`, `ffi_brlapi`, `ffi_louis`
  and `ffi_openvino` had no code. They are gone, and so is the layer `presentation`. Each one comes back with its
  first use, and its layer is decided then.
- OpenVINO is used through ONNX Runtime ([0110](0110-openvino-for-daniela.md)), so it needs no link of its own.
