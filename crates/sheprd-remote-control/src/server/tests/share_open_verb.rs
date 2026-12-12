//! `share-open`: the link comes on stdin, never as an argument, as its
//! fragment is the secret.

use super::*;

#[test]
fn share_open_takes_no_arguments() {
    assert_eq!(parse(args(&["share-open"])).unwrap(), Invocation::ShareOpen);
    assert_eq!(
        parse(args(&["share-open", "--help"])).unwrap(),
        Invocation::Help
    );
    let error = parse(args(&["share-open", "https://relay.example/share/#secret"])).unwrap_err();
    assert_eq!(error, ParseError::ShareOpenArgument);
    assert!(!error.to_string().contains("secret"));
    assert!(USAGE.contains("share-open < LINK"));
}
