# 0133. What the strict audit changed

Date: 2026-12-25. The reports have
the evidence of each point.

## Decision

These rules replace what earlier decisions said:

- Echo: what is typed is said in any editable object with a known role, such as
  the body of a mail or an address bar. A password and a terminal stay out. With
  the immediate echo, nothing is said while the window is not active.
- Locks: Num Lock never changes a key of web navigation, and Caps Lock changes
  only the letters pressed alone.
- Held keys: only a movement repeats. Any other command answers once for each
  press. In Plasma and with the reader's own keyboard, the reader repeats the
  movements by itself, after half a second.
- Own keyboard: a keyboard is captured only while the desktop of this user is on
  the screen, as logind says. In a text console the keys go to the console.
- Lost events: the focus, the web navigation, the reading of a page and its
  summary wait for the answer about the focus. None of them closes by itself.
- Web pages: a page that has changed keeps the line that was being read. After
  four changes in its objects, its lines are taken as they are.
- Say all: it has no limit of paragraphs, it starts at the cursor of the
  application, and it goes on after a line that has no sound.
- D-Bus: a complete message that cannot be read is left out. Only a broken header
  ends the connection. The session bus is opened again after its loss.
- Trust: an application can add or remove only its own objects, only the registry
  can say that another one has gone, and control characters never reach a voice.
- Daniela: if her thread ends or stops for 30 seconds, the reader ends and systemd
  starts it again. Where eSpeak cannot separate clauses, eSpeak speaks instead.
- Every reader key answers, also when it has nothing to read.

The second round, of the same day, added these:

- Notices: with any voice, a notice waits for the phrase that sounds and takes the
  place of the ones after it. "Say all" then repeats the line that did not sound.
- Focus: a control whose announcement was cut by the frame of the desktop or by
  the window switcher is said again, with its window, when it gets the focus back.
- What a letter brings, such as the proposal of an address bar, goes after its echo.
- An answer never undoes a change that the application told after the question.
- A line or a sentence that does not fit in a phrase is read by parts that end in a
  whole word.
- Alerts: the changes that a page makes at once are said in the order of the page.
  The reader waits 10 ms for the last of them, and uses at most half of the
  questions that an application answers at once. The rest is for the user's keys.
- Selection: when only the cursor moves, a known selection is asked again, because
  the browsers do not always tell that it is gone.
- Own keyboard: it copies the wheels of the keyboards that it captures. If it
  cannot capture any in five seconds, the reader says it once.

The third round added these:

- A selection that goes through several objects of an editor or a page, such as
  paragraphs, lists, quotes or links, is read object by object, in their order.
  Only what was not selected before is said, up to 64 characters. The rest is
  counted, and each new line counts as one character. If the application needs
  more than 0.4 s, only "Selección entre varios objetos" is said.
- The mirror may not have an object that has just appeared. When a phrase needs
  it, as with the word of a spelling window, the reader asks the application.

The second reading, by codi and codi2, added these:

- Answers: each question to an application has a number. What an event said after
  a question is newer than its answer, also if other questions were sent later.
- Unknown objects: a text is never said while the role of its object is unknown or
  may have changed. The reader asks for the role first.
- Uninstalling: the reader is removed last, and only when the previous one already
  reads. `--forzar` removes it anyway. An update that fails leaves what there was.
- Login screens: a reader has 3 seconds to end. After them it is killed, because
  the session of the user cannot wait for it.
- Going back in "say all" goes to the previous part that sounded, also inside a
  long sentence. A reading that was left in another window is not resumed.
- Several alerts: when one has waited 250 ms, it is said with all those that go
  before it in the page.
- What cannot be read says that it is not available. The time never falls back to
  UTC, and two batteries whose units differ weigh the same.

- Files that the user can replace, such as the preferences, a voice, the time zone
  and the X11 cookies, are opened without waiting and checked once open. A pipe in
  their place never holds the start.
- What the session bus says of Orca is a state and not a queue, so no burst can
  hide that it has left.
- The role of each object is followed until its text is taken, also in a selection
  and in the cells of a row.
- A new key, or another window or control, leaves the old questions without an
  answer.

The fourth reading added these:

- An object whose path is longer than 256 bytes does not exist for the reader, because the
  beginning of that path may be another object.
- After lost events the role of an object is in doubt, also if its answer was on its way.
- An Orca that was there before the reader keeps the keys and the voice.
- A reading, a list or a focus that cannot be said gives its reason instead of silence. An
  application that refuses to describe its focus is asked for one second.
- An installer replaces files only after everything else has worked, and nobody stops a reader
  before the next one speaks.
- A process of the login screens is waited for by naps. A timer apart could end another process.
- A new question about the selection never leaves the last change unsaid.
- A page that is not busy any more is not stale either, because Firefox only tells the first.

The fifth reading added these:

- A role belongs to one object. If a cache, a loss of events or an answer of another type takes
  its place, nothing of that object is said until its role is asked again.
- A voice without room refuses a phrase before it cuts the one that sounds. What was refused waits
  its turn, and an alert goes before the rest.
- A live text waits for its page and for its attributes, and is not said in another window.
- Each key is read in the mode in which it was typed. A reader key without its release ends by
  itself.
- An accessibility bus that has its own address does not need the session bus, and each
  application has one direct connection.
- An installer leaves the account with a reader that speaks, or says exactly what is missing. What
  could not go back stays saved. The switches of GNOME and of Plasma count the same.
- When both readers of a login screen fail, they start again after 1 second, and each time a bit
  later, up to 32 seconds.
- The evidence of the gate is about the sources that were there before its first step.
- A test or a measurement only touches files, services and processes of its own, and fails if it
  could not measure.

The sixth reading added these:

- Only what is surely known can silence something. A policy, a role or a page in doubt is asked again
  before a change is dropped.
- A phrase that waits belongs to a page or to an application, and is lost when the user leaves it.
- Any role that the reader does not know is private, also above the object that has the text.
- A lost notice of the registry is remembered apart from the queue, because nothing else repeats it.
- An uninstaller deletes without recursion what was a file, and keeps its records until all is gone.

The seventh reading and the first real use in an old laptop added these:

- A letter waits three seconds for the application, because a browser in an old computer takes more
  than one. The letters that come all together are said in order, and a key cuts them.
- A letter typed while another field opens belongs to that field. It is kept only if nothing secret
  could be written where it was typed, and said only if the new field is known to be public.
- The sound of the web mode is chosen by the user: a tone, a word or nothing.
- Control silences the voice, and Control again goes on a few words before that place, as VoiceOver
  does. It goes on when it is released, because it may be the beginning of a shortcut. Any other key
  or another focus forgets the pause. A notice that comes meanwhile does not take its place.
- The menu of Cinnamon does not tell a program that was already visited. The installer adds a small
  extension to Cinnamon, and the uninstaller takes it away.

The last readings added these:

- A continuous reading that breaks says so after the sentence that sounds. Only the end of the text is
  silent.
- What the application did not answer is not the same as what does not exist, and each one has its
  words.
- An answer that has no room in the voice waits, unless something newer was asked or said.
- A text that does not fit ends in a whole word and says that there is more.
- Nothing is said of a state from the lack of another one, except that an expandable object that is not
  expanded is collapsed. GTK never tells that state, and without it closing a branch would be silent.
- A question that an application had no room for is asked again. Notices leave half of each connection
  for what the user does, also those of the desktop.
- An installer notes what it adds and takes away only that. What fails goes back, also the voice.
- What waits for the voice belongs to a control, a window, a page or an application, and goes away with it.
- A time that passes without an answer is not a refusal. It is asked again, and then the reader says that it
  could not know.
- A test that did nothing does not pass.
- The reader's notices about itself are said once, so no key silences them while they wait.
- An answer that waits goes before the notices, and what is resumed waits for its first phrase.
- What a newer key replaced is told only if it failed, and after the answer of that key.
- A key that is held repeats for twenty seconds at most. Nobody holds one so long, and a release that was
  lost would cut the voice for ever.
- When PipeWire fails twice, the first cause decides. A connection that can be tried again is tried again,
  although a worse failure came later: a reader that ends is worse than one more attempt.
- An installer takes away only the files whose sums it noted.
- A paragraph that gets the focus is told by its text, not by its role. An arrow asks for its own unit, and
  Tab, Enter or a click for the line. What is new of the way to it, such as a table, goes before.
- A selection that changed and cannot be read is told without its text.
- A check judges each answer in its own step, in order. The same words in another step prove nothing.
- A measurement counts the keys that had no answer. Without most of them there is no comparison.
- What is measured belongs to one run: its own marks, its own files, and processes that end on time.
- The commit of a version only has the version. What came during the verification was not verified.
- An answer that was asked before events were lost, or before a page loaded again, confirms nothing.
- An answer of another type than the one that was asked is a failure, not an empty value.
- A name that comes from another object is told only while the role of that object is known and public.
- A figure that does not cover everything says so. One battery is not told as all of them.
- A phrase of a page waits until every object around it is known to be public.
- What is refused by a full voice belongs to the control where it was said, and waits only there.
- A key that was taken for a page already left is answered, because the application did not get it.
- After lost events of a keyboard, a key whose release is still in the queue is down until then.
- The desktop that the reader serves has to be known. Without an answer, a text console is not taken.
- A check of the machine keeps its log and its evidence in the folder of its own run.
- What was private when its text was asked is not told later, although the object is public again or is gone.
- A notice that was confirmed is told, with general words if its text never comes.
- Offsets are counted as each toolkit counts them, also after an emoji.
- A text that was cut says so, wherever it was cut.
- A line without sound ends as any other one, so that nothing waits for it.
- An installer notes a file before it puts it in its place, and a file of the user in that place is copied first.
- A library that two packages use is noted by both, and it goes away with the last one.
- A question that failed is not the answer «there is nothing».
- A tag names the commit that was checked, and not the last one of the branch.
- A removal that left something of the user keeps an empty record, so that the next one knows that it is over.
- What an installation from before left is known by the sums that were published, and not by its name.
- A file that a failed run put in its place goes away, and what it replaced comes back as the same kind of file.
- A setting that already said the same is not of the installer.
- From a console nobody knows which desktop hears a reader, unless there is only one.
- A name is lent to another object only while its own is known and public. The same holds for a value and an echo.
- An answer whose type is not the one of the question is asked again, and never told as if it were empty.
- A phrase that the voice cannot say is given once more. Then the reading goes on, and says that a part is missing.
- The end of a reading that the browser cut is told, because it sounds like the end of the page.
- A long output of a terminal keeps its end without a notice. Only a word that was cut has one, or each command
  would end with it.
- A long name says that there is more in the same place where it is said.
- Nothing that waits for an application or for the bus holds the thread of the keys, at the start or after a loss.
- An object that says two opposite things of itself tells neither of them.
- Two texts that did not fit are not the same text, although their beginnings are.
- A key that the applications saw go down goes up for them where it really did.
- Only what the registry says of another application counts. From anyone else, it is their own signal that was lost.
- What was learned of a focus goes behind its name when the voice has no room yet.
- An order of the user leaves the places where an earlier jump was still trying to go.
- More than 4096 calls that wait at once for an answer of the reader get none. To stop reading the bus until they fit
  would also stop the answers that the reader waits for.
- What is inside a password is as secret as the password. An object around it that nobody knows does not count, or
  whole applications would be silent.
- A text that waits keeps the object that wrote it, and it is asked again just before speaking.
- An answer that was asked in a window is not said in another one.
- A key that is not given to the reader neither cuts the voice nor counts as the cause of what comes later.
- A manager that has no room for a notice of the reader gets it later. That is not a failure of the reader.
- A reader that nobody follows on a login screen ends, because it could go on into the session of a user.
- Without a note that can be read whole, a file is not of the installer unless its content is a published one.

## Why

Each rule corrects a case in which the reader was silent, said something false or
took keys that were not its own. Silence is the worst of them, because a blind
user cannot tell it from a computer that has stopped.
