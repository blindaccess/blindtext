use super::*;

fn object(id: u32) -> ObjectId {
    ObjectId::new(id).unwrap()
}

// A change with this place whose phrase is known since a moment.
fn ready(order: u32, since: Instant) -> Turn {
    let part = object(order);
    Turn {
        order: u64::from(order),
        stage: Stage::Ready { part, since },
        ..Turn::FREE
    }
}

// A change that waits for the answer about its object.
fn asking(kind: LiveChange, part: Option<ObjectId>) -> Turn {
    Turn {
        stage: Stage::Asking {
            part,
            kind: Some(kind),
            in_doubt: true,
        },
        ..Turn::FREE
    }
}

// Take the next phrase and give its object.
fn take(
    turns: &mut [Turn],
    settled: bool,
    now: Instant,
    holds: impl Fn(ObjectId, ObjectId) -> bool,
) -> Option<u32> {
    let index = next_turn(turns, settled, now, holds)?;
    let part = turns[index].said_part().unwrap();
    turns[index].stage = Stage::Free;
    Some(part.input_value())
}

// Say everything that is ready and give the objects.
fn say_all(turns: &mut [Turn], now: Instant) -> Vec<u32> {
    std::iter::from_fn(|| take(turns, true, now, apart)).collect()
}

// No object of most of these tests contains another.
fn apart(_outer: ObjectId, _inner: ObjectId) -> bool {
    false
}

// Firefox tells of a link before the text that has it, and both are known at the same moment, or
// the text a bit later. The text goes first, and does not make the link wait for ever.
#[test]
fn an_object_goes_before_what_it_has_inside() {
    let now = Instant::now();
    let holds =
        |outer: ObjectId, inner: ObjectId| (outer.input_value(), inner.input_value()) == (9, 5);
    let mut turns = vec![ready(5, now), ready(9, now), ready(7, now)];
    let said: Vec<_> = std::iter::from_fn(|| take(&mut turns, true, now, holds)).collect();
    assert_eq!(said, [9, 5, 7]);
    for stage in [
        asking(LiveChange::Text, Some(object(9))).stage,
        Stage::Held { part: object(9) },
    ] {
        let outer = Turn {
            order: 9,
            stage,
            ..Turn::FREE
        };
        let mut turns = vec![ready(5, now), outer];
        assert_eq!(take(&mut turns, true, now, holds), None);
        assert_eq!(take(&mut turns, true, now + LONGEST_HOLD, holds), Some(5));
    }
}

// The places are used again in any order, and the phrases still follow the changes.
#[test]
fn phrases_follow_the_order_of_the_changes() {
    let now = Instant::now();
    let mut turns = vec![ready(3, now), Turn::FREE, ready(1, now), ready(2, now)];
    // While more changes may come nothing is said, but not for ever.
    assert_eq!(take(&mut turns, false, now, apart), None);
    let mut waited = vec![ready(4, now)];
    let late = now + LONGEST_HOLD;
    assert_eq!(take(&mut waited, false, late, apart), Some(4));
    assert_eq!(say_all(&mut turns, now), [1, 2, 3]);
}

// The last change waited longer than the one before it: both are said, and nothing is late.
#[test]
fn a_late_phrase_brings_the_ones_before_it() {
    let start = Instant::now();
    let after = |milliseconds| start + Duration::from_millis(milliseconds);
    let mut turns = vec![ready(3, start), ready(2, after(200)), ready(4, after(240))];
    let said: Vec<_> = std::iter::from_fn(|| take(&mut turns, false, after(250), apart)).collect();
    assert_eq!(said, [2, 3]);
    let mut limits = turns.iter().filter_map(Turn::last_wait);
    assert!(limits.all(|limit| limit > after(250)));
}

// The third paragraph was reported first, and a change without a place goes last.
#[test]
fn simultaneous_changes_follow_the_page() {
    let now = Instant::now();
    let mut turns = [Turn::FREE; CAPACITY];
    for (slot, order, place) in [
        (4, 11, Some(3)),
        (0, 12, None),
        (7, 13, Some(1)),
        (2, 14, Some(2)),
    ] {
        turns[slot] = ready(order, now);
        turns[slot].place = place.map(object);
    }
    let compare = |one: Option<ObjectId>, other: Option<ObjectId>| {
        let place = |object: Option<ObjectId>| object.map_or(u32::MAX, ObjectId::input_value);
        place(one).cmp(&place(other))
    };
    let orders = page_orders(&turns, 14, compare);
    assert_eq!((orders[1], orders[7], orders[0]), (0, 11, 14));
    for (turn, order) in turns.iter_mut().zip(orders) {
        turn.order = order;
    }
    assert_eq!(say_all(&mut turns, now), [13, 14, 11, 12]);
}

// With every place taken, a new text goes in the one of a removal.
#[test]
fn a_new_text_takes_the_place_of_a_removal() {
    let mut turns = vec![
        asking(LiveChange::Addition, None),
        asking(LiveChange::Removal, None),
    ];
    assert_eq!(free_turn(&turns, LiveChange::Text, false), Some(1));
    // a removal that the page surely wants to tell only leaves its place to something as sure
    turns[1].is_sure = true;
    assert_eq!(free_turn(&turns, LiveChange::Text, false), None);
    assert_eq!(free_turn(&turns, LiveChange::Text, true), Some(1));
    assert_eq!(free_turn(&turns, LiveChange::Removal, true), None);
    turns.push(Turn::FREE);
    assert_eq!(free_turn(&turns, LiveChange::Text, false), Some(2));
    turns.remove(1);
    turns.pop();
    assert_eq!(free_turn(&turns, LiveChange::Text, false), None);
    // what is surely live does not wait for what nobody knows yet
    assert_eq!(free_turn(&turns, LiveChange::Text, true), Some(0));
    turns[0].is_sure = true;
    assert_eq!(free_turn(&turns, LiveChange::Text, true), None);
}

// A phrase that is known keeps its place, whatever comes.
#[test]
fn a_known_phrase_does_not_leave_its_place() {
    let now = Instant::now();
    let held = Turn {
        stage: Stage::Held { part: object(2) },
        ..Turn::FREE
    };
    assert_eq!(
        free_turn(&[ready(1, now), held], LiveChange::Text, true),
        None
    );
    assert_eq!(held.last_wait(), None);
}
