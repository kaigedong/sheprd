//! `call NAME`: one operation for Sheprd on another computer's `Link`.

use super::{options::USAGE, *};

#[test]
fn call_takes_one_name_and_nothing_else() {
    assert_eq!(
        parse(args(&["call", "checkpoint.list"])).unwrap(),
        Invocation::Call {
            name: "checkpoint.list".into()
        }
    );
    assert!(parse(args(&["call"])).is_err());
    assert!(parse(args(&["call", "a", "b"])).is_err());
    assert!(USAGE.contains("call NAME < REQUEST.json"));
}
