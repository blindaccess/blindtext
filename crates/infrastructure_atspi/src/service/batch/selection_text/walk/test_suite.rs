use super::*;

const MARK: char = OBJECT_REPLACEMENT;

/// An object of a pretend document, with the ones that its marks stand for.
struct Node {
    path: &'static str,
    text: String,
    selected: (usize, usize),
    is_block: bool,
    inside: Vec<Node>,
}

fn node(path: &'static str, text: &str, selected: (usize, usize), inside: Vec<Node>) -> Node {
    Node {
        path,
        text: text.replace('#', "\u{fffc}"),
        selected,
        is_block: !path.starts_with("link"),
        inside,
    }
}

fn range((start, end): (usize, usize)) -> RangeText {
    RangeText::new_item(start, end, end).unwrap()
}

// The place of a mark after an emoji is the one that the application gives.
#[test]
fn an_emoji_may_count_as_two() {
    let mut walk = Walk::new_item();
    let mut out = TextFixed::<64>::new_item();
    walk.begin("/text", range((0, 3)));
    assert_eq!(walk.need(&mut out), Need::Text(range((0, 3))));
    walk.take_text("😀\u{fffc}", &mut out);
    assert_eq!(walk.need(&mut out), Need::Object(2));
    walk.enter(
        &Selected {
            path: "/link",
            range: range((0, 1)),
            is_block: false,
            role: None,
        },
        &mut out,
    );
    walk.need(&mut out);
    walk.take_text("a", &mut out);
    assert_eq!(walk.need(&mut out), Need::Nothing);
    assert_eq!(out.as_str(), "😀a");
}

// Taking a crab out of a selection is one character less, although its application counts two.
#[test]
fn a_wide_character_leaves_as_one() {
    let mut walk = Walk::new_item();
    // the text of the focus, whose mark is a link with one letter
    let mut select = |end, text: &str| {
        let mut out = TextFixed::<64>::new_item();
        walk.begin("/text", range((0, end)));
        walk.need(&mut out);
        walk.take_text(text, &mut out);
        assert_eq!(walk.need(&mut out), Need::Object(0));
        let link = Selected {
            path: "/link",
            range: range((0, 1)),
            is_block: false,
            role: None,
        };
        walk.enter(&link, &mut out);
        walk.need(&mut out);
        walk.take_text("x", &mut out);
        if let Need::Text(_) = walk.need(&mut out) {
            walk.take_text(text.trim_start_matches(MARK), &mut out);
        }
        assert_eq!(walk.need(&mut out), Need::Nothing);
        let difference = walk.difference();
        walk.remember();
        difference
    };
    let characters = |added, withdrawn| SelectionDifference::Characters { added, withdrawn };
    assert_eq!(select(4, "\u{fffc}a🦀"), characters(3, 0));
    assert_eq!(select(2, "\u{fffc}a"), characters(0, 1));
    assert_eq!(select(4, "\u{fffc}a🦀"), characters(1, 0));
}

fn find<'a>(root: &'a Node, path: &str) -> Option<&'a Node> {
    if root.path == path {
        return Some(root);
    }
    root.inside.iter().find_map(|child| find(child, path))
}

// Answer the walk as a browser does, and give the text that was not selected before.
fn read(walk: &mut Walk, root: &Node) -> String {
    let mut out = TextFixed::<4096>::new_item();
    walk.begin(root.path, range(root.selected));
    loop {
        let need = walk.need(&mut out);
        if need == Need::Nothing {
            return out.as_str().to_owned();
        }
        let object = find(root, walk.path()).unwrap();
        match need {
            Need::Text(asked) => {
                let characters = object.text.chars().skip(asked.startup_state());
                let text: String = characters.take(asked.sequence_length()).collect();
                walk.take_text(&text, &mut out);
            }
            Need::Object(place) => {
                let before = object.text.chars().take(place);
                let index = before.filter(|item| *item == MARK).count();
                let link = IndexLink::new_item(i32::try_from(index).unwrap());
                assert!(walk.link().is_none() || walk.link() == link);
                walk.note_link(link);
                let child = &object.inside[index];
                let object = Selected {
                    path: child.path,
                    range: range(child.selected),
                    is_block: child.is_block,
                    role: None,
                };
                walk.enter(&object, &mut out);
            }
            Need::Nothing => {}
        }
    }
}

fn characters(added: usize, withdrawn: usize) -> SelectionDifference {
    SelectionDifference::Characters { added, withdrawn }
}

// Three paragraphs, with the ranges that Firefox and Chromium give for each selection.
fn editor(selected: (usize, usize), parts: [(usize, usize); 3]) -> Node {
    let [one, two, three] = parts;
    let inside = vec![
        node("p1", "uno", one, vec![]),
        node("p2", "dos", two, vec![]),
        node("p3", "tres", three, vec![]),
    ];
    node("editor", "###", selected, inside)
}

// Going up line by line says each new line, and coming back counts what is left out.
#[test]
fn says_only_what_changes_between_paragraphs() {
    let mut walk = Walk::new_item();
    let last = editor((1, 3), [(0, 0), (3, 3), (0, 4)]);
    assert_eq!(read(&mut walk, &last), "\ntres");
    assert_eq!(walk.difference(), characters(5, 0));
    walk.remember();
    assert!(walk.is_inside);

    let two = editor((0, 3), [(3, 3), (0, 3), (0, 4)]);
    assert_eq!(read(&mut walk, &two), "\ndos");
    assert_eq!(walk.difference(), characters(4, 0));
    walk.remember();

    assert_eq!(read(&mut walk, &last), "");
    assert_eq!(walk.difference(), characters(0, 4));
    walk.remember();

    let all = editor((0, 3), [(0, 3), (0, 3), (0, 4)]);
    assert_eq!(read(&mut walk, &all), "uno\ndos");
    walk.remember();
    assert_eq!(walk.known_total(), Some(12));
}

// Lists, quotes and links are read in their place.
#[test]
fn reads_objects_inside_objects() {
    let list = vec![
        node("i1", "• pan", (0, 5), vec![]),
        node("i2", "• leche", (0, 7), vec![]),
    ];
    let quote = vec![
        node("q1", "cita uno", (0, 4), vec![]),
        node("q2", "cita dos", (0, 0), vec![]),
    ];
    let link = vec![node("link1", "mira esto", (0, 9), vec![])];
    let inside = vec![
        node("p1", "Hola # ya.", (0, 10), link),
        node("list", "##", (0, 2), list),
        node("quote", "##", (0, 1), quote),
    ];
    let mut walk = Walk::new_item();
    let root = node("editor", "###", (0, 3), inside);
    let expected = "Hola mira esto ya.\n• pan\n• leche\ncita";
    assert_eq!(read(&mut walk, &root), expected);
    assert_eq!(walk.difference(), characters(expected.chars().count(), 0));
}

// A mail has its own text after the quoted objects, and that text may be selected first.
#[test]
fn goes_from_the_text_of_the_focus_into_its_objects() {
    let mail = |selected, quoted| {
        let inside = vec![node("quote", "> si\n", quoted, vec![])];
        node("mail", "#abc", selected, inside)
    };
    let mut walk = Walk::new_item();
    walk.plain = Some(range((1, 4)));
    assert_eq!(read(&mut walk, &mail((0, 4), (2, 5))), "si\n\n");
    assert_eq!(walk.difference(), characters(4, 0));
    walk.remember();
    // Without objects the ranges of the focus are enough again.
    assert_eq!(read(&mut walk, &mail((2, 4), (0, 0))), "");
    assert_eq!(walk.difference(), characters(0, 5));
    walk.remember();
    assert!(!walk.is_inside);
}

// A long text comes in pieces, and one that is shorter than its range ends there.
#[test]
fn reads_a_long_text_by_pieces() {
    let mut walk = Walk::new_item();
    let long = "y".repeat(PIECE + 9);
    let text = format!("{long}#");
    let inside = vec![node("p", "fin", (0, 40), vec![])];
    let root = node("editor", &text, (0, PIECE + 10), inside);
    assert_eq!(read(&mut walk, &root), format!("{long}fin"));
}

// The walk stops at the first object that cannot be followed.
#[test]
fn does_not_ask_for_more_than_what_it_follows() {
    let mut walk = Walk::new_item();
    let paths: Vec<&'static str> = (0..200)
        .map(|number| &*Box::leak(format!("p{number}").into_boxed_str()))
        .collect();
    let inside = paths.iter().map(|path| node(path, "x", (0, 1), vec![]));
    let root = node("editor", &"#".repeat(200), (0, 200), inside.collect());
    let read = read(&mut walk, &root);
    assert!(read.len() < 2 * 200 - 1);
    assert_eq!(walk.difference(), SelectionDifference::TooLong);
}

// What cannot be followed says so, and the next selection that can is new.
#[test]
fn a_selection_that_is_too_long_is_not_compared() {
    let mut walk = Walk::new_item();
    let mut root = node("p", "x", (0, 1), vec![]);
    for path in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        root = node(path, "#", (0, 1), vec![root]);
    }
    // The deepest object counts as one character, and leaves its mark.
    assert_eq!(read(&mut walk, &root), "\u{fffc}");
    assert_eq!(walk.difference(), characters(1, 0));

    walk.give_up();
    assert_eq!(walk.difference(), SelectionDifference::TooLong);
    walk.remember();
    assert_eq!((walk.is_inside, walk.known_total()), (true, None));
    let last = editor((1, 3), [(0, 0), (3, 3), (0, 4)]);
    assert_eq!(read(&mut walk, &last), "\ntres");
    assert_eq!(walk.difference(), characters(5, 0));
    walk.forget();
    assert!(!walk.is_inside);
}

// An object that cannot be read leaves its mark, so the texts around it never seem to be joined.
#[test]
fn an_unreadable_object_leaves_its_mark() {
    let mut walk = Walk::new_item();
    let mut out = TextFixed::<64>::new_item();
    walk.begin("editor", range((0, 3)));
    assert_eq!(walk.need(&mut out), Need::Text(range((0, 3))));
    walk.take_text("A\u{fffc}B", &mut out);
    assert_eq!(walk.need(&mut out), Need::Object(1));
    walk.pass_unreadable(&mut out);
    assert_eq!(walk.need(&mut out), Need::Text(range((2, 3))));
    walk.take_text("B", &mut out);
    assert_eq!(walk.need(&mut out), Need::Nothing);
    assert_eq!(out.as_str(), "A\u{fffc}B");
    assert_eq!(walk.difference(), characters(3, 0));
}
