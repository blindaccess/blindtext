# 0137. Where each part of the reader goes

Date: 2026-12-29. It goes on from [0136](0136-the-reader-loop-is-taken-apart.md).

## Problem

- `startup_layer` should only build the parts and join them, and it has the whole reader loop.
- Of the files of the loop, 108 name `infrastructure_atspi`. Most of them only for the mirror, which is a copy in memory
  and has nothing to do with the bus, or for types that belong to `domain`.

## Decision

From the inside out:

- `domain`: the types that everybody shares, such as `ReferenceObject`, `ChangeText` and `KeyEvent`. Each one is imported
  from there. No adapter gives them again as its own.
- `accessible_mirror`: the copy in memory of what the applications say. It depends only on `domain`. It takes named changes
  (`Change`) and whole cards (`ObjectCard`), and does not know where they come from.
- `application_layer`: the decisions, one part for each matter, and the ports.
- `infrastructure_*`: one for each technology. `infrastructure_atspi` translates the messages (`MirrorFeed`), and
  `infrastructure_speech` says what can be done about a refused phrase (`SpeechRefusal`).
- `reader_loop`: receives each event, asks the parts and does what they say. It is the presentation.
- `startup_layer`: the program, its options and the composition.

## How

- One step in each commit, with the same behavior, and the tests pass in each one.
- First a module loses its dependencies where it is, and later it moves.
- A port is added when it cuts a real dependency. One with a hundred methods and a single adapter is a copy of the
  adapter.
- The architecture test keeps what is done: the list of files that still name an adapter only gets shorter.
- The speed is measured again before the version.

## Done

- The shared types are in `domain`, and the voice answers with `SpeechRefusal` and an opaque `VoiceMark`.
- The mirror is the package `accessible_mirror`. It does not know the messages of the bus, and it does not show its
  tables, its texts nor its indexes: `usage` tells how full they are.
- What an object lets do is an `Interface`, and not the text of its name. A name with a mistake had made the reader say
  that nothing was selected in a field that it could not read.
- `reader_loop` is out of `startup_layer`, which has the options, the composition and the diagnostics. The loop does not
  know how the voice, the audio or the keyboard are mounted.
- What the loop asks of the computer goes through the port `ReaderHost`: the battery, the usage, the zone, the browsers
  and the preference of the voice.
- What each key means is decided in `application_layer::reader_keys`: the reader key, its table and the command of each
  one. `infrastructure_wayland` reads the keyboard with it.
- The loop knows the keyboard as `KeyReader`, and the session of the user as `SessionBus`, with its `Clipboard`. The
  adapter knows that the clipboard has two managers, and which one goes first. The loop only asks.
- What an application tells comes as an `AccessibleEvent`, which says what happened. The names of AT-SPI end in
  `infrastructure_atspi::translated_event`.
- What an application is asked goes through `application_layer::queries`: thirty small ports, one for each matter, and
  not one with a hundred methods. Fourteen ways of telling how a question goes are now two, `Reply` and `Search`, and
  four errors are one, `QueryRefusal`.
- The voice is `VoiceOutput` and the output of its sound is `SoundOutput`. `infrastructure_voice_output` joins the engine
  with the sound, and is the only one that knows both.
- When each thing happens is in `application_layer::marks`, because the loop, the keyboard and the sound share it.
- `startup_layer` mounts the keyboard, connects with the session, follows its service and raises the threads. What it
  gives to the loop is in `reader_loop::surroundings`.
- One file of the loop, `applications.rs`, chooses who brings the applications. No other one names an adapter, and
  `crates/architecture_tests/tests/reader_loop.rs` keeps it so.
- The ports and the use cases that only the tests used are gone. Each one comes back with its first use.

## What stays

- `ReaderLoop` still has most of its methods in many files. A decision goes on moving to `application_layer` when it has a
  state of its own, as [0136](0136-the-reader-loop-is-taken-apart.md) says.
- General names, such as `spoken_text` and `file_path`, are changed with the piece that uses them.
