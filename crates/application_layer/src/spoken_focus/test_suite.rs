use super::*;

fn id(number: u32) -> ObjectId {
    ObjectId::new(number).unwrap()
}

fn chain(ids: &[u32]) -> AncestorChain {
    AncestorChain::read(|buffer| {
        for (slot, number) in buffer.iter_mut().zip(ids) {
            *slot = id(*number);
        }
        ids.len()
    })
}

// A control in a window.
fn control(window: u32, object: u32) -> FocusPlace {
    FocusPlace {
        window: id(window),
        object: id(object),
        is_window: false,
    }
}

// A memory in which a control of the first window was said, and a clock from then.
fn said() -> (SpokenFocus, impl Fn(u64) -> Instant) {
    let start = Instant::now();
    let mut memory = SpokenFocus::starting(start);
    memory.ancestors.enter(chain(&[1, 3]), false);
    memory.remember(control(1, 5), start);
    let after = move |milliseconds| start + Duration::from_millis(milliseconds);
    (memory, after)
}

// The focus goes to a frame of the desktop and comes back.
#[test]
fn a_focus_that_returns_is_not_said_again() {
    let (mut memory, after) = said();
    let window = FocusPlace {
        window: id(9),
        object: id(9),
        is_window: true,
    };
    assert_eq!(memory.meet(window), FocusReturn::New);
    memory.remember(window, after(5));
    // what was known then is known again, whatever was said meanwhile
    memory.ancestors.know(chain(&[9]));
    assert_eq!(memory.meet(control(1, 5)), FocusReturn::Heard);
    assert_eq!(memory.ancestors.known().as_slice(), [id(1), id(3)]);
    // its own window was already named before it
    let own = FocusPlace {
        object: id(1),
        is_window: true,
        ..control(1, 1)
    };
    assert!(matches!(memory.meet(own), FocusReturn::Heard));
    assert_eq!(memory.meet(control(1, 6)), FocusReturn::New);
    assert_eq!(memory.meet(control(2, 5)), FocusReturn::New);
}

// Another focus cut the phrase, so the user has not heard it.
#[test]
fn a_focus_that_was_cut_is_said_again() {
    let (mut memory, after) = said();
    memory.note_cut();
    assert_eq!(memory.meet(control(1, 5)), FocusReturn::Unheard);
    memory.remember(control(1, 5), after(20));
    assert!(matches!(memory.meet(control(1, 5)), FocusReturn::Heard));
}

// The user leaves a window and comes back, or the desktop does it by itself in one movement.
#[test]
fn a_return_to_a_window_is_said_unless_the_desktop_did_it() {
    for (back, is_forgotten) in [(1_014, false), (1_150, false), (1_151, true), (9_000, true)] {
        let (mut memory, after) = said();
        assert!(!memory.follow_windows(None, Some((id(1), after(1_000)))));
        assert_eq!(memory.left_window(), Some(id(1)));
        let activated = Some((id(1), after(back)));
        assert_eq!(memory.follow_windows(activated, None), is_forgotten);
        assert_eq!(
            (memory.place().is_none(), memory.left_window()),
            (is_forgotten, None)
        );
    }
}

// Another window is activated some time after the focus was said.
#[test]
fn another_window_makes_the_last_focus_old() {
    let (mut memory, after) = said();
    assert!(!memory.follow_windows(Some((id(2), after(100))), None));
    assert!(memory.follow_windows(Some((id(2), after(200))), None));
    assert_eq!(
        (memory.place(), memory.meet(control(1, 5))),
        (None, FocusReturn::New)
    );
    // there is nothing else to forget
    assert!(!memory.follow_windows(Some((id(3), after(900))), None));
}

// A batch brings both events. The last one tells where the user is.
#[test]
fn the_last_change_of_a_batch_tells_the_window_that_was_left() {
    let (mut memory, after) = said();
    // left and activated at once
    let left = Some((id(1), after(1_000)));
    assert!(!memory.follow_windows(Some((id(1), after(1_010))), left));
    assert_eq!(memory.left_window(), None);
    // activated and left
    let left = Some((id(1), after(2_000)));
    assert!(!memory.follow_windows(Some((id(1), after(1_990))), left));
    assert_eq!(memory.left_window(), Some(id(1)));
    // a batch without windows changes nothing
    assert!(!memory.follow_windows(None, None));
    assert_eq!(memory.left_window(), Some(id(1)));
    assert!(memory.take_left_window() && !memory.take_left_window());
}

// The window was not in the mirror when its control was said.
#[test]
fn the_window_of_the_last_focus_is_learned_later() {
    let (mut memory, _) = said();
    memory.correct_window(control(2, 6));
    memory.correct_window(FocusPlace {
        is_window: true,
        ..control(2, 5)
    });
    assert_eq!(memory.place(), Some(control(1, 5)));
    memory.correct_window(control(2, 5));
    assert!(matches!(memory.meet(control(2, 5)), FocusReturn::Heard));
}
