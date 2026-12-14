use super::*;

#[test]
fn config_commands_list_set_and_validate_sound_preferences() -> anyhow::Result<()> {
    let (_temp, path, local, daemon) = files()?;
    let catalog = Config::catalog_at(&path)?;
    for (key, value) in [("sound.enabled", "false"), ("sound.theme", "orc")] {
        assert!(catalog.iter().any(|row| row.key == key));
        assert!(Config::edit_key_at(
            &local,
            &daemon,
            key,
            Some(parse_value(value))
        )?);
    }
    let sound = Config::check_files_at(&path, &daemon)?.sound;
    assert!(!sound.enabled);
    assert_eq!(sound.theme, SoundTheme::Orc);
    let before = fs::read_to_string(&local)?;
    assert!(
        Config::edit_key_at(&local, &daemon, "sound.theme", Some(parse_value("unknown"))).is_err()
    );
    assert_eq!(fs::read_to_string(&local)?, before);
    Ok(())
}
