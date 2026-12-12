#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn setting_the_token_cap_keeps_the_rest_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        "# my caps\nmax_agents = 3\nmax_tokens_per_day = 1000\nherdr_session = \"work\"\n",
    )
    .unwrap();
    set_tokens_per_day(&path, 25_000_000).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# my caps"), "{text}");
    let read = Settings::read(&path).unwrap();
    assert_eq!(read.caps.max_tokens_per_day, 25_000_000);
    assert_eq!(read.caps.max_agents, 3);
    assert_eq!(read.herdr_session.as_deref(), Some("work"));
}

#[test]
fn setting_the_token_cap_creates_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("config.toml");
    set_tokens_per_day(&path, 4_000_000).unwrap();
    assert_eq!(
        Settings::read(&path).unwrap().caps.max_tokens_per_day,
        4_000_000
    );
}

#[test]
fn a_file_the_daemon_cannot_read_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "unknown_key = 1\n").unwrap();
    assert!(set_tokens_per_day(&path, 4_000_000).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "unknown_key = 1\n");
}
