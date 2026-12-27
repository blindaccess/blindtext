use super::*;

#[test]
fn advance_requires_progress_within_text() {
    assert_eq!(validate_progress(100, 105, 0, 101).unwrap(), 1);
    assert_eq!(validate_progress(100, 105, 4, 105).unwrap(), 5);
    for (previous, following) in [(0, 99), (0, 100), (2, 102), (2, 101), (0, 106)] {
        assert!(matches!(
            validate_progress(100, 105, previous, following),
            Err(ErrorEspeak::PhonemesInvalid)
        ));
    }
}

#[test]
fn limited_copy_splits_clauses_and_detects_cancellation() {
    let mut destination = [0; 5];
    let mut written_items = 0;
    // SAFETY: the literals are valid C strings during both copies.
    unsafe {
        copy_phonemes(
            c"a".as_ptr(),
            &mut destination,
            &mut written_items,
            &mut || true,
        )
        .unwrap();
        copy_phonemes(
            c"bc".as_ptr(),
            &mut destination,
            &mut written_items,
            &mut || true,
        )
        .unwrap();
    }
    assert_eq!(&destination[..written_items], b"a bc");
    // SAFETY: the literal is a valid C string.
    let outcome = unsafe {
        copy_phonemes(
            c"z".as_ptr(),
            &mut destination,
            &mut written_items,
            &mut || true,
        )
    };
    assert!(matches!(
        outcome,
        Err(ErrorEspeak::DestinationPhonemesInsufficient)
    ));
    // SAFETY: cancelled before reading the valid literal.
    let outcome = unsafe { copy_phonemes(c"z".as_ptr(), &mut [], &mut 0, &mut || false) };
    assert!(matches!(outcome, Err(ErrorEspeak::PhonemizationCancelled)));
}

unsafe extern "C" fn two_clauses(
    cursor: *mut *const c_void,
    mode_text: c_int,
    mode_phonemes: c_int,
    terminator: *mut c_int,
) -> *const c_char {
    if (mode_text, mode_phonemes) != (1, 2) {
        return std::ptr::null();
    }
    // SAFETY: the walk passes a C string with NUL and two valid output pointers.
    unsafe {
        let startup_state = (*cursor).cast::<c_char>();
        match CStr::from_ptr(startup_state).to_bytes() {
            b"ab" => {
                *cursor = startup_state.add(1).cast();
                *terminator = 0x7410_1014;
                c"".as_ptr()
            }
            b"b" => {
                *cursor = std::ptr::null();
                *terminator = -37;
                c"β".as_ptr()
            }
            _ => std::ptr::null(),
        }
    }
}

#[test]
fn ipa_copy_and_terminators_preserve_empty_clauses() {
    let mut area = [0; 2];
    let base = area.as_ptr();
    let mut results = Vec::new();
    let end_point = deliver_clauses(
        Some(two_clauses),
        c"ab",
        &mut area,
        || true,
        |clause| {
            assert_eq!(clause.ipa.as_ptr(), base);
            results.push((clause.ipa.to_owned(), clause.terminator));
            ControlFlow::Continue(())
        },
    )
    .unwrap();
    assert_eq!(end_point, ControlFlow::<()>::Continue(()));
    assert_eq!(
        results,
        [(String::new(), 0x7410_1014), ("β".to_owned(), -37)]
    );
}

#[test]
fn respects_receiver_cutoff_and_per_clause_limit() {
    let end_point = deliver_clauses(
        Some(two_clauses),
        c"ab",
        &mut [],
        || true,
        |c| ControlFlow::Break(c.terminator),
    )
    .unwrap();
    assert_eq!(end_point, ControlFlow::Break(0x7410_1014));
    let mut provided = 0;
    let outcome = deliver_clauses(
        Some(two_clauses),
        c"ab",
        &mut [0],
        || true,
        |_| {
            provided += 1;
            ControlFlow::<()>::Continue(())
        },
    );
    assert!(matches!(
        outcome,
        Err(ErrorEspeak::DestinationPhonemesInsufficient)
    ));
    assert_eq!(provided, 1);
}

#[test]
fn rejects_missing_extension_and_cancellation_without_delivery() {
    let outcome = deliver_clauses(
        None,
        c"",
        &mut [],
        || true,
        |_| -> ControlFlow<()> { unreachable!() },
    );
    assert!(matches!(outcome, Err(ErrorEspeak::TerminatorNoAvailable)));
    let mut queries = 0;
    let outcome = deliver_clauses(
        Some(two_clauses),
        c"ab",
        &mut [],
        || {
            queries += 1;
            queries < 3
        },
        |_| -> ControlFlow<()> { unreachable!() },
    );
    assert!(matches!(outcome, Err(ErrorEspeak::PhonemizationCancelled)));
}

#[test]
fn rejects_cursor_splitting_utf8_and_null_phonemes() {
    let input_entry = "á";
    let mut response = ResponseC {
        phonemes: c"".as_ptr(),
        cursor: input_entry.as_ptr().wrapping_add(1).cast(),
        terminator: 0,
    };
    assert!(matches!(
        response.following(input_entry, 0),
        Err(ErrorEspeak::PhonemesInvalid)
    ));
    response.phonemes = std::ptr::null();
    response.cursor = std::ptr::null();
    assert!(matches!(
        response.following(input_entry, 0),
        Err(ErrorEspeak::PhonemesInvalid)
    ));
}
