# 0140. The orders and the review are types of their own, and only the loop speaks

Date: 2026-12-31. It goes on from [0139](0139-the-parts-that-left-the-loop.md), which left this as the next step.

## Decision

- `Desk` (`event_loop/desk.rs`) has what every order needs: the applications, the computer, the language, the causes, the
  place of the focus and the phrase that is being written. It has no voice.
- An order is a type with its own state. It takes the `Desk` and gives an `Answer`: nothing, the phrase that it wrote, a
  phrase that goes after the one of a newer key, or the unit of the review to read.
- `ReaderLoop::give` is the only place that turns an answer into speech. So an order cannot speak by itself, nor reach the
  voice, the announcements or the state of another order.
- What only the loop knows comes as an argument: the object that has the focus, if its text can be read, which focus it is,
  or whether a question about the focus is on its way.

## The parts

- `ActionsRequest`, `LinkRequest`, `SelectionRequest`, `ExtentsRequest` and `Navigator`, which also has the tables. The
  default button and the status bar have no state, so they are functions.
- `Review` has the open view, the elements of the page, the saved places and the web mode. `audit/commands.rs` is what the
  loop does for it, and `audit/render.rs` still says the unit, because it needs the voice.

## What stays in the loop

- The title of a window, reading all, the pause with Control and the choice of the voice: they follow the voice or the
  events while they work.
- `ReaderLoop` went from 688 methods to about 540. The rest collects events, asks about the focus or speaks.

## How to add an order

- Give it a type with its question, a method that asks and one that advances, both with the `Desk` and an `Answer`. The
  loop only calls them and gives the answer.
- If a new key makes its answer old, leave it in `cancel_answers` or in `Navigator::note_key`.
