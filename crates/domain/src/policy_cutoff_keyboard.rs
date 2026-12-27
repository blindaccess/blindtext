//! pure policy to decide which keystrokes cut the speech.

/// defines which keyboard events interrupt speech generation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PolicyCutoffKeyboard {
    /// any keystroke interrupts the speech.
    AnyKeystroke,
    /// only the keystroke of a control key interrupts the speech.
    OnlyControl,
    /// any keystroke except that of a lone modifier; control does cut, as in orca.
    AnyKeystrokeExceptModifiers,
}

impl PolicyCutoffKeyboard {
    /// indicates whether the event cuts the speech.
    ///
    /// Releases never interrupt the speech; the caller resolves whether a keystroke corresponds to
    /// control according to its keyboard map. A policy that distinguishes lone modifiers needs
    /// [`debe_cortar_evento`](Self::debe_cortar_evento).
    #[must_use]
    pub const fn must_cut(self, pressed_key: bool, control_check: bool) -> bool {
        self.must_cut_event(pressed_key, control_check, false)
    }

    /// like [`debe_cortar`](Self::debe_cortar), with the key classified as a modifier. A lone
    /// modifier does not cut, except control: this is orca's policy.
    #[must_use]
    pub const fn must_cut_event(
        self,
        pressed_key: bool,
        control_check: bool,
        is_modifier: bool,
    ) -> bool {
        pressed_key
            && match self {
                Self::AnyKeystroke => true,
                Self::OnlyControl => control_check,
                Self::AnyKeystrokeExceptModifiers => !is_modifier || control_check,
            }
    }
}

#[cfg(test)]
mod test_suite {
    use super::PolicyCutoffKeyboard;

    #[test]
    fn applies_both_policies_to_key_down_and_key_up() {
        let cases = [
            (PolicyCutoffKeyboard::AnyKeystroke, false, false, false),
            (PolicyCutoffKeyboard::AnyKeystroke, false, true, false),
            (PolicyCutoffKeyboard::AnyKeystroke, true, false, true),
            (PolicyCutoffKeyboard::AnyKeystroke, true, true, true),
            (PolicyCutoffKeyboard::OnlyControl, false, false, false),
            (PolicyCutoffKeyboard::OnlyControl, false, true, false),
            (PolicyCutoffKeyboard::OnlyControl, true, false, false),
            (PolicyCutoffKeyboard::OnlyControl, true, true, true),
        ];

        for (policy, pressed_key, control_check, anticipated) in cases {
            let truncates = policy.must_cut(pressed_key, control_check);
            if anticipated {
                assert!(truncates);
            } else {
                assert!(!truncates);
            }
        }
    }

    #[test]
    fn modifiers_alone_do_not_cut_except_control() {
        let policy = PolicyCutoffKeyboard::AnyKeystrokeExceptModifiers;
        assert!(!policy.must_cut_event(true, false, true));
        assert!(policy.must_cut_event(true, true, true));
        assert!(policy.must_cut_event(true, false, false));
        assert!(!policy.must_cut_event(false, false, false));
    }
}
