use super::*;
use core::prelude::v1::test;

#[test]
fn only_the_flag_asks_for_a_new_app() {
    let args = |list: &[&str]| list.iter().map(Into::into).collect::<Vec<_>>();
    assert!(wants_new(&args(&["--new-instance"])));
    assert!(wants_new(&args(&["--classic", "--new-instance"])));
    assert!(!wants_new(&args(&[])));
    assert!(!wants_new(&args(&["--classic"])));
}

#[test]
fn the_moonframe_relaunch_drops_only_the_flag() {
    let args = |list: &[&str]| list.iter().map(Into::into).collect::<Vec<_>>();
    assert_eq!(without_flag(&args(&["--new-instance"])), Some(args(&[])));
    assert_eq!(
        without_flag(&args(&["--dev", "--new-instance"])),
        Some(args(&["--dev"]))
    );
    assert_eq!(without_flag(&args(&[])), None);
    assert_eq!(without_flag(&args(&["--check"])), None);
}
