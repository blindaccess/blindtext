//! The words of a pending phrase, and which of them may not be said later.

use std::fmt::Write as _;

use domain::TextFixed;

use super::CAPACITY_TEXT;

/// A part of the pending text that may not be said later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingPart {
    /// The content of the field, which is only said while the field is public.
    Content,
    /// What other objects say of the focus, such as its label, while they are public.
    Related,
}

/// How many stretches of the phrase are told apart. Any more go with the last one.
const MOST_STRETCHES: usize = 16;

/// A stretch of the pending text, and whose words it has.
#[derive(Clone, Copy, Debug, Default)]
struct Stretch {
    start: usize,
    /// It is only said while the field is public.
    is_content: bool,
    /// It comes from other objects, and is only said while those are public.
    is_related: bool,
    /// It is the value of the control, which may be another one by now.
    is_value: bool,
}

impl Stretch {
    // Tell whether it has words of this part.
    const fn is_of(&self, part: PendingPart) -> bool {
        match part {
            PendingPart::Content => self.is_content,
            PendingPart::Related => self.is_related,
        }
    }
}

/// The words of the phrase, in stretches that may go away one by one.
#[derive(Debug, Default)]
pub struct PhraseParts {
    phrase: TextFixed<CAPACITY_TEXT>,
    stretches: [Stretch; MOST_STRETCHES],
    /// How many of them there are.
    amount: usize,
    /// The phrase still waits, and has something to say.
    is_open: bool,
}

impl PhraseParts {
    // Start with these words, which are of nobody else.
    pub(super) fn open(&mut self, phrase: &str) {
        self.phrase.clear();
        let _ = self.phrase.write_str(phrase);
        (self.stretches[0], self.amount) = (Stretch::default(), 1);
        self.is_open = true;
    }

    // Nothing else is added to it.
    pub(super) const fn close(&mut self) {
        self.is_open = false;
    }

    pub(super) const fn is_open(&self) -> bool {
        self.is_open
    }

    pub(super) fn phrase(&self) -> &str {
        self.phrase.as_str()
    }

    /// The pending text is the value of the control.
    pub fn mark_value(&mut self) {
        self.mark(PendingPart::Content);
        self.change_all(|stretch| stretch.is_value = true);
    }

    /// Leaves the value of the control, which is another one now. What came after it still waits. Tells
    /// whether there was one.
    pub fn drop_value(&mut self) -> bool {
        let has_value = self.is_open && self.has_stretch(|stretch| stretch.is_value);
        if has_value {
            self.leave(|stretch| stretch.is_value);
        }
        has_value
    }

    /// Adds the content of the field after the pending text. Tells whether there was one.
    pub fn add_guarded(&mut self, phrase: &str) -> bool {
        if self.is_open {
            self.begin(Stretch {
                is_content: true,
                ..Stretch::default()
            });
            let _ = write!(self.phrase, " {phrase}");
        }
        self.is_open
    }

    /// Adds what was learned of the same focus after its first part, which nobody has heard yet.
    pub fn add_continuation(&mut self, phrase: &str) {
        self.begin(Stretch {
            is_content: true,
            is_related: true,
            ..Stretch::default()
        });
        let _ = write!(self.phrase, ", {phrase}");
    }

    /// Adds a change of the focus after the pending text, which is the one that names it. It can be said
    /// whatever happens to the field and to its label.
    pub fn add_change(&mut self, phrase: &str) {
        self.begin(Stretch::default());
        let _ = write!(self.phrase, ", {phrase}");
    }

    /// The pending text, if there is one, is all of this part.
    pub fn mark(&mut self, part: PendingPart) {
        self.change_all(|stretch| match part {
            PendingPart::Content => stretch.is_content = true,
            PendingPart::Related => stretch.is_related = true,
        });
    }

    /// Tells whether some of the pending text is of this part.
    #[must_use]
    pub fn has(&self, part: PendingPart) -> bool {
        self.is_open && self.has_stretch(|stretch| stretch.is_of(part))
    }

    /// Leaves a part. The rest, such as the name of the field or a change of its state, still waits.
    pub fn drop_part(&mut self, part: PendingPart) {
        self.leave(|stretch| stretch.is_of(part));
    }

    // The stretches of the phrase.
    fn known_stretches(&self) -> &[Stretch] {
        self.stretches.get(..self.amount).unwrap_or_default()
    }

    fn has_stretch(&self, is_one: impl Fn(&Stretch) -> bool) -> bool {
        self.known_stretches().iter().any(is_one)
    }

    fn change_all(&mut self, change: impl Fn(&mut Stretch)) {
        self.stretches.iter_mut().take(self.amount).for_each(change);
    }

    // Begin another stretch where the phrase ends now.
    fn begin(&mut self, stretch: Stretch) {
        if let Some(place) = self.stretches.get_mut(self.amount) {
            *place = Stretch {
                start: self.phrase.len(),
                ..stretch
            };
            self.amount += 1;
        } else if let Some(last) = self.stretches.last_mut() {
            last.is_content |= stretch.is_content;
            last.is_related |= stretch.is_related;
        }
    }

    // Write the phrase again without some of its stretches.
    fn leave(&mut self, is_left: impl Fn(&Stretch) -> bool) {
        let whole = std::mem::replace(&mut self.phrase, TextFixed::new());
        let (stretches, amount) = (self.stretches, self.amount);
        self.amount = 0;
        for (index, stretch) in stretches.iter().enumerate().take(amount) {
            if is_left(stretch) {
                continue;
            }
            let end = stretches
                .get(index + 1)
                .filter(|_| index + 1 < amount)
                .map_or(whole.len(), |next| next.start);
            let text = whole.as_str().get(stretch.start..end).unwrap_or_default();
            // what goes first now has nothing to be told apart from
            let text = if self.amount == 0 {
                text.trim_start_matches([',', ' '])
            } else {
                text
            };
            self.begin(*stretch);
            let _ = self.phrase.write_str(text);
        }
        if self.phrase.is_empty() {
            self.is_open = false;
        }
    }
}
