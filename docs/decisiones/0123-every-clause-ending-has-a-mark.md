# 0123. Every clause ending of eSpeak has a mark

Date: 2026-12-23.

## Context

Daniela receives the phonemes of eSpeak clause by clause, and each clause
ends with a numeric code. The reader accepted eight exact codes and rejected
the others, together with the whole phrase. The rejected codes include the
one of the ellipsis. As a result, "Guardar como…" or "Print…, elemento de
menú" made no sound with Daniela, while eSpeak read them. A text of about
1,000 characters without punctuation, which eSpeak cuts by itself, was also
silent.

It was found by timing the File menu of Firefox: the five items with an
ellipsis did not answer.

## Decision

- The mark comes from the fields of the code: clause type, intonation and
  pause. An unknown combination falls back to a full stop or a comma.
- An ellipsis inside a sentence sounds as a semicolon.
- A clause cut by eSpeak continues after a space. The cut can fall inside
  a word when there is no space nearby, and that is better than silence.

## Consequences

- No text loses its phrase because of its punctuation. Only a damaged
  language label is still an error.
- Texts of more than 2,048 bytes in one phrase are still rejected, as
  before. The web review reads by lines and does not reach that size.
