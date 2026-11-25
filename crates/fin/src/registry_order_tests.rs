//! Registry order (arch D54 Task 6, #230): every row carries its own `ord`, and
//! [`commands`] lists them by `(ord, name)`, so where a row is declared (which file, which
//! position in it) decides nothing. The order is observable: the server names the first
//! matching command in registry order, and `fin help` and the map print in it.

use super::{Command, commands, in_order, rows};

fn names<'a>(list: impl IntoIterator<Item = &'a Command>) -> Vec<&'a str> {
    list.into_iter().map(|c| c.name).collect()
}

#[test]
fn order_is_by_ord() {
    let declared: Vec<&'static Command> = rows().collect();
    let expected = names(commands());
    // Shuffling the declarations (reversed, rotated) changes nothing.
    let reversed = declared.iter().rev().copied();
    assert_eq!(names(in_order(reversed)), expected);
    let mut rotated = declared.clone();
    rotated.rotate_left(declared.len() / 3);
    assert_eq!(names(in_order(rotated.into_iter())), expected);
}

#[test]
fn ords_are_positive_and_unique() {
    let mut last = 0;
    for c in commands() {
        assert!(
            c.ord > last,
            "{}: ord {} is not past the row before ({last}); every row has its own ord",
            c.name,
            c.ord
        );
        last = c.ord;
    }
}
