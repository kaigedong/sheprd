use super::*;

#[test]
fn only_headers_at_the_expected_branch_can_be_clean() {
    let clean = "# branch.oid abc\n# branch.head feature\n# branch.upstream origin/feature\n";
    assert_eq!(read(clean, "feature"), Some(("abc", false)));
    for change in [
        "1 M. staged",
        "1 .M modified",
        "? new",
        "u UU conflict",
        "2 R. moved",
    ] {
        assert_eq!(
            read(&format!("{clean}{change}"), "feature"),
            Some(("abc", true))
        );
    }
    assert_eq!(read(clean, "other"), None);
    assert_eq!(
        read("# branch.oid abc\n# branch.head (detached)", "(detached)"),
        None
    );
    assert_eq!(read("# branch.head feature", "feature"), None);
    assert_eq!(read("# branch.oid abc", "feature"), None);
    assert_eq!(read("", "feature"), None);
}
