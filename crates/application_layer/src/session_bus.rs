//! What the reader asks of the session of the user: the other reader, the clipboard and the orders of
//! other programs.
//!
//! Nothing here waits. A question goes out, and its answer is looked for in a later round.

use std::time::Instant;

use domain::TextFixed;

/// The bytes of the clipboard that are read, whole letters only.
pub const CLIPBOARD_TEXT: usize = 512;
/// The bytes of a phrase that another program asks to say.
pub const ORDERED_TEXT: usize = 512;

/// The connection with the session, while there is one. Dropping it gives up the name of the reader.
pub trait SessionBus: Send {
    /// Whether the session has ended the connection.
    fn is_closed(&self) -> bool;

    /// Whether another copy of this reader has taken its place.
    fn is_replaced(&self) -> bool;

    /// Lets another copy take the place of this one, which attends the request from now on.
    fn accept_replacement(&mut self);

    /// Asks again, without waiting, for what the session refused to tell.
    fn keep_watching(&mut self);

    /// The next order of another program.
    fn next_order(&mut self) -> Option<SessionOrder>;

    /// Tells whether Orca is there, and whether the keyboard was released since the last look.
    fn look_at_orca(&self) -> OrcaNow;

    /// The clipboard of the session.
    fn clipboard(&mut self) -> &mut dyn Clipboard;
}

/// What is known now of Orca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrcaNow {
    /// It is running.
    pub is_present: bool,
    /// The keyboard was released since the last look.
    pub released_keyboard: bool,
}

/// What another program may ask of the reader.
#[expect(clippy::large_enum_variant, reason = "the phrase stays inline")]
pub enum SessionOrder {
    Present(TextFixed<ORDERED_TEXT>),
    Quit,
    ReloadPreferences,
}

impl SessionOrder {
    /// Whether nothing that comes later will be done.
    #[must_use]
    pub const fn ends_the_reader(&self) -> bool {
        matches!(self, Self::Quit | Self::ReloadPreferences)
    }
}

/// The clipboard. Each question has its own answer, and a new one replaces the previous of its kind.
pub trait Clipboard {
    /// When something was copied for the last time.
    fn last_copy(&self) -> Option<Instant>;

    /// Asks for the text. Tells whether the question could go out.
    fn ask(&mut self, question: ClipboardQuestion) -> bool;

    /// Looks for the answer, and writes its text once it is there.
    fn answer(
        &mut self,
        question: ClipboardQuestion,
        text: &mut TextFixed<CLIPBOARD_TEXT>,
    ) -> ClipboardAnswer;

    /// Gives up a question, if it was asked.
    fn forget(&mut self, question: ClipboardQuestion);

    /// Starts to write a text. Tells whether it could.
    fn write(&mut self, edit: ClipboardEdit, text: String) -> bool;

    /// How the writing goes.
    fn writing(&mut self) -> ClipboardWriting;
}

/// Why the text of the clipboard is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardQuestion {
    /// To confirm what a key has just copied. A text that does not fit whole is no answer.
    LastCopy,
    /// The user wants to know what there is. The start of a long text is enough.
    Contents,
}

/// How a question of the clipboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAnswer {
    Waiting,
    Ready,
    Unavailable,
}

/// What to do with the text that the clipboard has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardEdit {
    Copy,
    Append,
}

/// How the writing of a text goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardWriting {
    Pending,
    Written,
    Unavailable,
}
