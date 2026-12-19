use super::*;

model::config_contract!(keeps_the_config_contract, |check| {
    let dir = tempfile::tempdir().unwrap();
    let not_created_yet = dir.path().join("tarkka");
    check(&ConfigFolder::new(not_created_yet));
});

#[test]
fn opening_settings_creates_the_file_and_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ConfigFolder::new(dir.path().join("tarkka"));

    let file = folder.settings_file().unwrap();

    let file = file.unwrap();
    assert_eq!(file, dir.path().join("tarkka").join("settings.toml"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "");
}

#[cfg(unix)]
#[test]
fn opening_settings_through_a_dangling_symlink_creates_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let dotfiles = dir.path().join("dotfiles").join("tarkka.toml");
    let link = dir.path().join("settings.toml");
    std::os::unix::fs::symlink(&dotfiles, &link).unwrap();

    let file = ConfigFolder::new(dir.path().into())
        .settings_file()
        .unwrap();

    assert_eq!(file, Some(link.clone()));
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&dotfiles).unwrap(), "");
}
