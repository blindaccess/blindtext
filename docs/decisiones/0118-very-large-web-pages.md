# 0118. Very large web pages

Date: 2026-12-22. It corrects defects found on the physical laptop.

## Context

Browsing Wikipedia with Firefox on the HP laptop left headings, links and
arrows silent. A test page with 3000 sections reproduced it on VM 201.
Four causes added up:

- Loading the page fills the event channel. After a loss the mirror
  distrusts the focus, and only a new focus event made it valid again. The
  reader was silent until the first Tab.
- The first review started while Firefox was still building the page. It
  failed once and was never tried again.
- The list of children did not fit the 64 KiB of the direct connection, so
  the reader knew only a few lines and announced a false end.
- Firefox announces the parent of each object it exposes for the first
  time. The reader took each notice as a change of the page and restarted
  its reading without end.

## Decision

- After a loss that may include the focused application, the reader asks
  again for its focused object, in silence, and insists every 250 ms while
  the application does not answer.
- A page that gives no text is tried again up to seven times, with waits
  from 250 ms to 16 s.
- A parent with more than 512 children is read through the shared bus,
  which accepts 1 MiB.
- A parent or role notice about an object that the mirror does not know
  does not restart the reading.
- A jump asks the browser for its target, for up to 3 seconds, before
  discarding it. If the page did not finish answering, the reader says so
  and does not claim that there are no more elements.
- After a jump beyond the lines already read, the arrows wait for those
  lines. They do not continue from the old position.

## Verification

VM 201, Firefox ESR, page with 3000 sections, eight CPUs. Before: silence
until the first Tab, then "No hay otro elemento de ese tipo" and "Límite de
la revisión". After: headings, links and arrows speak before and after Tab,
in document order. Reading the whole tree took 4.3 s and its text 4.1 s;
the nearby lines were ready in less than one second.

The laptop has not repeated this test yet.

## Far jumps (2026-12-23)

A test page with 9,994 paragraphs under one parent showed two more gaps:
H failed when the target was far away, and the arrows after a jump did not
continue from the target.

- The search inside the browser has its own limit of 5 seconds. The reader
  sends the question about the target as soon as it knows it, and no
  longer waits for the next turn of its loop.
- Children are requested in groups of 64 around the object being read, not
  only from the start of the page. The reader remembers up to 96 groups
  per page.
- A list with more than 512 children may take up to 5 seconds, always in
  the background.
- At the edge of the lines already read, the reader says that it is
  looking for text while more lines are on their way. It says "Límite de
  la revisión" only at the real end.

- If the application does not answer about a focused object in time, the
  reader asks once more, at once, and waits up to 5 seconds for the reply
  without stopping its loop. It repeats this for about two minutes, and
  announces the object as soon as it knows it. Before, a browser busy
  building a large page left the reader without a focus: it ignored every
  key of the navigation mode until the next focus change.
- That question ignores the pause given to applications that do not
  answer. A first version respected it, and the button was announced 15
  seconds late.

Evidence.

## Consequences

- During the first seconds, a line may lack the name of its links.
- A page has no maximum number of direct children. A jump far away costs
  the time the browser takes to search it.

On 2026-12-25 [decision 0133](0133-what-the-strict-audit-changed.md): after a loss,
the web navigation, the reading and the summary of the page also wait for the answer about the focus.
